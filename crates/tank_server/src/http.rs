//! Zero-dependency HTTP/1.1 static file & API server for single-port HTTP + WebSocket serving.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use flate2::write::GzEncoder;
use flate2::Compression;

use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::telemetry::MAX_REPLAY_BYTES as MAX_REPLAY_UPLOAD_BYTES;
use crate::ServerState;

const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_POST_BODY_BYTES: usize = 8 * 1024;
const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(5);
const HTTP_WRITE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a kept-alive connection may sit idle before its next request (also sent as `Keep-Alive`).
const HTTP_KEEP_ALIVE_IDLE: Duration = Duration::from_secs(5);
/// Requests served on one connection before the server closes it.
const HTTP_MAX_REQUESTS_PER_CONNECTION: u32 = 1000;

const CACHE_NO_STORE: &str = "no-cache, no-store, must-revalidate";
const CACHE_STATIC_1D: &str = "public, max-age=86400";
const CACHE_NO_CACHE: &str = "no-cache";
/// Largest file the server gzips (the game's wasm is about 2 MB).
const MAX_GZIP_SOURCE_BYTES: u64 = 16 * 1024 * 1024;

/// Gzipped copy of a static file, keyed by path, with the file version it was made from.
type GzipCache = HashMap<PathBuf, (String, Vec<u8>)>;

/// Gzipped copies of static files, made once per file version (`etag`) and reused.
static GZIP_CACHE: LazyLock<Mutex<GzipCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));

static PREFS_IO_LOCK: Mutex<()> = Mutex::new(());

/// Peek enough of an incoming TCP connection to classify WebSocket upgrade vs plain HTTP.
pub(crate) async fn peek_http_head(stream: &TcpStream, buf: &mut [u8]) -> io::Result<usize> {
    let mut last_n = 0usize;
    loop {
        let n = stream.peek(buf).await?;
        if n == 0 {
            return Ok(0);
        }
        if contains_header_terminator(&buf[..n])
            || is_websocket_upgrade(&buf[..n])
            || n >= buf.len()
        {
            return Ok(n);
        }
        if n == last_n {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        last_n = n;
    }
}

/// Returns `true` if the peeked HTTP header block contains `Upgrade: websocket` (case-insensitive).
pub(crate) fn is_websocket_upgrade(header_bytes: &[u8]) -> bool {
    let header_slice = match find_header_terminator(header_bytes) {
        Some(end) => &header_bytes[..end],
        None => header_bytes,
    };
    let Ok(text) = std::str::from_utf8(header_slice) else {
        return false;
    };
    for line in text.lines().skip(1) {
        let line = line.trim_end_matches('\r');
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("upgrade")
                && value
                    .split(',')
                    .any(|tok| tok.trim().eq_ignore_ascii_case("websocket"))
            {
                return true;
            }
        }
    }
    false
}

/// Returns `true` if `ip` is IPv4/IPv6 loopback (`127.0.0.0/8`, `::1`, or `::ffff:127.0.0.0/104`).
pub(crate) fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return true;
            }
            match v6.octets() {
                [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, a, b, c, d] => {
                    Ipv4Addr::new(a, b, c, d).is_loopback()
                }
                _ => false,
            }
        }
    }
}

/// Serve plain HTTP/1.1 requests (`GET` / `HEAD` / `POST`) on one connection, one after another,
/// so a browser loading the page's hundred-odd files reuses a few connections instead of opening
/// one per file. Returns `true` when the next request on the connection is a WebSocket upgrade,
/// left unread for the WebSocket handshake; `false` once the connection is done.
pub(crate) async fn serve_http_until_upgrade(
    stream: &TcpStream,
    state: &ServerState,
    peer_ip: IpAddr,
) -> bool {
    let Ok(local_addr) = stream.local_addr() else {
        return false;
    };
    // One whole header block fits, so each request is read off the socket exactly.
    let mut peek_buf = vec![0u8; MAX_HTTP_HEADER_BYTES];
    let mut served = 0u32;
    loop {
        let wait = if served == 0 { HTTP_READ_TIMEOUT } else { HTTP_KEEP_ALIVE_IDLE };
        let peeked = match timeout(wait, peek_http_head(stream, &mut peek_buf)).await {
            Ok(Ok(n)) if n > 0 => n,
            _ => return false,
        };
        if is_websocket_upgrade(&peek_buf[..peeked]) {
            return true;
        }
        served += 1;
        let may_keep_alive = served < HTTP_MAX_REQUESTS_PER_CONNECTION;
        let head = &peek_buf[..peeked];
        if !serve_one_request(stream, state, peer_ip, local_addr.port(), head, may_keep_alive).await {
            return false;
        }
    }
}

/// Read one request whose header block is `head` (peeked, not yet read), answer it, and say
/// whether the connection can carry another one.
async fn serve_one_request(
    stream: &TcpStream,
    state: &ServerState,
    peer_ip: IpAddr,
    port: u16,
    head: &[u8],
    may_keep_alive: bool,
) -> bool {
    let Some(header_end) = find_header_terminator(head) else {
        // Header block larger than the limit: answer whatever arrives, then close.
        let raw_req = match timeout(HTTP_READ_TIMEOUT, read_http_request(stream)).await {
            Ok(Ok(bytes)) if !bytes.is_empty() => bytes,
            _ => return false,
        };
        let response = build_http_response_at(&raw_req, state, peer_ip, port).await;
        let _ = timeout(HTTP_WRITE_TIMEOUT, write_response(stream, &response, false)).await;
        return false;
    };
    let content_len = parse_content_length(&head[..header_end]);
    // A body over the replay limit is read only one byte past it (the handler answers 413), and
    // the rest is left on the socket, so that connection must not be reused.
    let body_len = content_len.min(MAX_REPLAY_UPLOAD_BYTES + 1);
    let mut raw_req = Vec::with_capacity(header_end + 4);
    let total = header_end + 4 + body_len;
    if !matches!(timeout(HTTP_READ_TIMEOUT, read_exactly(stream, &mut raw_req, total)).await, Ok(Ok(()))) {
        return false;
    }
    let response = build_http_response_at(&raw_req, state, peer_ip, port).await;
    let keep_alive = may_keep_alive
        && body_len == content_len
        && !matches!(response.status_code, 400 | 413 | 500..)
        && wants_keep_alive(&raw_req[..header_end]);
    let written = timeout(HTTP_WRITE_TIMEOUT, write_response(stream, &response, keep_alive)).await;
    keep_alive && matches!(written, Ok(Ok(())))
}

/// HTTP/1.1 keeps a connection open unless the request says `Connection: close`; HTTP/1.0 and
/// anything unparsable get one answer and a close. So does a body whose length is not one plain
/// `Content-Length` (chunked, repeated or garbled), since its bytes could pass for the next request.
fn wants_keep_alive(header_bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(header_bytes) else {
        return false;
    };
    let mut lines = text.lines();
    if !lines.next().is_some_and(|line| line.trim_end().ends_with(" HTTP/1.1")) {
        return false;
    }
    let mut lengths = 0;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.eq_ignore_ascii_case("transfer-encoding")
            || (name.eq_ignore_ascii_case("connection")
                && value.split(',').any(|tok| tok.trim().eq_ignore_ascii_case("close")))
        {
            return false;
        }
        if name.eq_ignore_ascii_case("content-length") {
            lengths += 1;
            if lengths > 1 || value.trim().parse::<usize>().is_err() {
                return false;
            }
        }
    }
    true
}

/// Read until `buf` holds `total` bytes, never past them (the next request stays on the socket).
async fn read_exactly(stream: &TcpStream, buf: &mut Vec<u8>, total: usize) -> io::Result<()> {
    let mut chunk = [0u8; 4096];
    while buf.len() < total {
        let want = (total - buf.len()).min(chunk.len());
        stream.readable().await?;
        match stream.try_read(&mut chunk[..want]) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

struct HttpResponse {
    status_code: u16,
    reason: &'static str,
    content_type: &'static str,
    cache_control: &'static str,
    extra_headers: String,
    body: Vec<u8>,
    head_only: bool,
}

impl HttpResponse {
    fn text(status_code: u16, reason: &'static str, body: &str, head_only: bool) -> Self {
        Self {
            status_code,
            reason,
            content_type: "text/plain; charset=utf-8",
            cache_control: CACHE_NO_STORE,
            extra_headers: String::new(),
            body: body.as_bytes().to_vec(),
            head_only,
        }
    }

    fn method_not_allowed() -> Self {
        Self {
            status_code: 405,
            reason: "Method Not Allowed",
            content_type: "text/plain; charset=utf-8",
            cache_control: CACHE_NO_STORE,
            extra_headers: "Allow: GET, HEAD, POST\r\n".to_owned(),
            body: b"405 Method Not Allowed\n".to_vec(),
            head_only: false,
        }
    }

    fn json(body: String, head_only: bool) -> Self {
        Self {
            status_code: 200,
            reason: "OK",
            content_type: "application/json; charset=utf-8",
            cache_control: CACHE_NO_STORE,
            extra_headers: String::new(),
            body: body.into_bytes(),
            head_only,
        }
    }
}

async fn read_http_request(stream: &TcpStream) -> io::Result<Vec<u8>> {
    let max_total = MAX_HTTP_HEADER_BYTES + MAX_REPLAY_UPLOAD_BYTES;
    let mut req = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];
    let mut expected_total: Option<usize> = None;

    loop {
        if let Some(target_len) = expected_total {
            if req.len() >= target_len {
                break;
            }
        }
        stream.readable().await?;
        match stream.try_read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let cap = expected_total.unwrap_or(max_total).min(max_total);
                let remaining = cap.saturating_sub(req.len());
                let take = n.min(remaining);
                req.extend_from_slice(&chunk[..take]);
                if expected_total.is_none() {
                    if let Some(hdr_end) = find_header_terminator(&req) {
                        let body_start = hdr_end + 4;
                        let content_len = parse_content_length(&req[..hdr_end]);
                        if content_len > MAX_REPLAY_UPLOAD_BYTES {
                            // Truncate safely; handler will reject 413.
                            expected_total = Some(body_start + MAX_REPLAY_UPLOAD_BYTES + 1);
                        } else {
                            expected_total = Some(body_start + content_len);
                        }
                        if req.len() >= expected_total.unwrap_or(body_start) {
                            break;
                        }
                    } else if req.len() >= MAX_HTTP_HEADER_BYTES {
                        break;
                    }
                }
            }
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(req)
}

fn parse_content_length(header_bytes: &[u8]) -> usize {
    let Ok(text) = std::str::from_utf8(header_bytes) else {
        return 0;
    };
    for line in text.lines().skip(1) {
        let line = line.trim_end_matches('\r');
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(n) = value.trim().parse::<usize>() {
                    return n;
                }
            }
        }
    }
    0
}

async fn write_response(stream: &TcpStream, resp: &HttpResponse, keep_alive: bool) -> io::Result<()> {
    let connection = if keep_alive {
        format!("Keep-Alive: timeout={}\r\n", HTTP_KEEP_ALIVE_IDLE.as_secs())
    } else {
        "Connection: close\r\n".to_owned()
    };
    let mut header = String::with_capacity(256);
    let _ = write!(
        header,
        "HTTP/1.1 {} {}\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: {}\r\n\
         X-Content-Type-Options: nosniff\r\n\
         {}\
         {}\r\n",
        resp.status_code,
        resp.reason,
        resp.content_type,
        resp.body.len(),
        resp.cache_control,
        resp.extra_headers,
        connection,
    );
    write_all(stream, header.as_bytes()).await?;
    if !resp.head_only && !resp.body.is_empty() {
        write_all(stream, &resp.body).await?;
    }
    Ok(())
}

async fn write_all(stream: &TcpStream, mut data: &[u8]) -> io::Result<()> {
    while !data.is_empty() {
        stream.writable().await?;
        match stream.try_write(data) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "failed to write HTTP response",
                ));
            }
            Ok(n) => data = &data[n..],
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Check the browser Origin against the *accepted socket*, never the caller-supplied Host header.
fn local_origin_allowed(headers: &str, port: u16) -> bool {
    let mut origins = headers.lines().skip(1).filter_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case("origin")
            .then(|| value.trim())
    });
    let Some(origin) = origins.next() else {
        return true;
    };
    if origins.next().is_some() {
        return false;
    }
    let Some(authority) = origin.strip_prefix("http://") else {
        return false;
    };
    loopback_authority(authority, port)
}

pub(crate) fn loopback_authority(authority: &str, port: u16) -> bool {
    // Default port is omitted by browsers, including for bracketed IPv6 hosts.
    if port == 80 && matches!(authority, "127.0.0.1" | "localhost" | "[::1]") {
        return true;
    }
    let Some((host, requested_port)) = authority.rsplit_once(':') else {
        return false;
    };
    matches!(host, "127.0.0.1" | "localhost" | "[::1]") && requested_port == port.to_string()
}

fn local_host_allowed(headers:&str, port:u16)->bool {
    let mut hosts=headers.lines().skip(1).filter_map(|line| {
        let (name,value)=line.split_once(':')?; name.eq_ignore_ascii_case("host").then(||value.trim())
    });
    hosts.next().is_some_and(|h|loopback_authority(h,port)) && hosts.next().is_none()
}
async fn build_http_response_at(
    raw_req: &[u8],
    state: &ServerState,
    peer_ip: IpAddr,
    listen_port: u16,
) -> HttpResponse {
    let is_loopback = is_loopback_ip(peer_ip);
    let header_end = find_header_terminator(raw_req).unwrap_or(raw_req.len());
    let Ok(header_str) = std::str::from_utf8(&raw_req[..header_end]) else {
        return HttpResponse::text(400, "Bad Request", "400 Bad Request\n", false);
    };
    let Some(request_line) = header_str.lines().next() else {
        return HttpResponse::text(400, "Bad Request", "400 Bad Request\n", false);
    };
    let mut parts = request_line.trim_end_matches('\r').split_whitespace();
    let Some(method) = parts.next() else {
        return HttpResponse::text(400, "Bad Request", "400 Bad Request\n", false);
    };
    let Some(target) = parts.next() else {
        return HttpResponse::text(400, "Bad Request", "400 Bad Request\n", false);
    };
    let Some(version) = parts.next() else {
        return HttpResponse::text(400, "Bad Request", "400 Bad Request\n", false);
    };
    if !version.starts_with("HTTP/") {
        return HttpResponse::text(400, "Bad Request", "400 Bad Request\n", false);
    }

    let (is_post, head_only) = match method {
        "GET" => (false, false),
        "HEAD" => (false, true),
        "POST" => (true, false),
        _ => return HttpResponse::method_not_allowed(),
    };

    let (raw_path, raw_query) = target
        .split_once('?')
        .map_or((target, ""), |(p, q)| (p, q));
    let Ok(decoded_path) = percent_decode(raw_path) else {
        return HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only);
    };
    if !decoded_path.starts_with('/') {
        return HttpResponse::text(400, "Bad Request", "400 Bad Request\n", head_only);
    }

    if (matches!(
        decoded_path.as_str(),
        "/api/preferences" | "/api/replays/save" | "/api/telemetry" | "/api/portraits"
    ) || decoded_path.starts_with("/api/portraits/")) && (!is_loopback || !local_origin_allowed(header_str, listen_port) || !local_host_allowed(header_str,listen_port))
    {
        return HttpResponse::text(
            403,
            "Forbidden",
            "403 Forbidden: local origin only\n",
            head_only,
        );
    }
    if is_post {
        let declared_len = parse_content_length(&raw_req[..header_end]);
        let body_start = header_end.saturating_add(4);
        let body_bytes = if body_start < raw_req.len() {
            let slice = &raw_req[body_start..];
            if declared_len > 0 && declared_len <= slice.len() {
                &slice[..declared_len]
            } else {
                slice
            }
        } else {
            b""
        };

        if decoded_path == "/api/replays/save" {
            if declared_len > MAX_REPLAY_UPLOAD_BYTES || body_bytes.len() > MAX_REPLAY_UPLOAD_BYTES
            {
                return HttpResponse::text(
                    413,
                    "Payload Too Large",
                    "413 Payload Too Large\n",
                    false,
                );
            }
            let tag = parse_query_param(raw_query, "tag").unwrap_or_else(|| "local".to_string());
            let repo_root = state.repo_root.clone();
            let body_owned = body_bytes.to_vec();
            return match tokio::task::spawn_blocking(move || {
                crate::telemetry::save_recorded_replay(&repo_root, &tag, &body_owned)
            })
            .await
            {
                Ok(Ok(fname)) if !state.repo_root.join("replays").join(&fname).is_file() => {
                    HttpResponse::text(500, "Internal Server Error", "missing replay", false)
                }
                Ok(Ok(fname)) => {
                    let url = format!("/replays/{}", percent_encode_path_segment(&fname));
                    let mut out = String::from("{\"ok\":true,\"file\":");
                    push_json_escaped(&mut out, &fname);
                    out.push_str(",\"url\":");
                    push_json_escaped(&mut out, &url);
                    out.push('}');
                    HttpResponse::json(out, false)
                }
                Ok(Err(reason)) => HttpResponse::text(400, "Bad Request", &reason, false),
                Err(_) => HttpResponse::text(
                    500,
                    "Internal Server Error",
                    "500 Internal Server Error\n",
                    false,
                ),
            };
        }

        if let Some(seat_str) = decoded_path.strip_prefix("/api/portraits/") {
            let Some(seat) = seat_str.parse::<u8>().ok().filter(|&s| usize::from(s) < PORTRAIT_SEATS) else {
                return HttpResponse::text(404, "Not Found", "404 Not Found\n", false);
            };
            if declared_len > tank_net::MAX_PORTRAIT_BYTES || body_bytes.len() > tank_net::MAX_PORTRAIT_BYTES {
                return HttpResponse::text(413, "Payload Too Large", "413 Payload Too Large\n", false);
            }
            if !body_bytes.is_empty() && !tank_net::portrait_bytes_ok(body_bytes) {
                return HttpResponse::text(
                    400,
                    "Bad Request",
                    "portrait must be a JPEG, PNG or WebP (or an animated TTAP) of a picture at most 4096 pixels a side and 2048 x 2048 in all\n",
                    false,
                );
            }
            let repo_root = state.repo_root.clone();
            let body_owned = body_bytes.to_vec();
            return match tokio::task::spawn_blocking(move || save_portrait(&repo_root, seat, &body_owned)).await {
                Ok(Ok(())) => HttpResponse::json("{\"ok\":true}".to_string(), false),
                Ok(Err(err_msg)) => HttpResponse::text(500, "Internal Server Error", &err_msg, false),
                Err(_) => HttpResponse::text(500, "Internal Server Error", "500 Internal Server Error\n", false),
            };
        }

        if decoded_path == "/api/preferences" {
            if declared_len > MAX_POST_BODY_BYTES || body_bytes.len() > MAX_POST_BODY_BYTES {
                return HttpResponse::text(
                    413,
                    "Payload Too Large",
                    "413 Payload Too Large\n",
                    false,
                );
            }
            let Ok(body_str) = std::str::from_utf8(body_bytes) else {
                return HttpResponse::text(400, "Bad Request", "invalid utf-8 body\n", false);
            };
            let clean_json = match validate_preferences_json_object(body_str) {
                Ok(valid) => valid.to_string(),
                Err(reason) => return HttpResponse::text(400, "Bad Request", reason, false),
            };
            let repo_root = state.repo_root.clone();
            return match tokio::task::spawn_blocking(move || {
                save_preferences_json(&repo_root, &clean_json)
            })
            .await
            {
                Ok(Ok(())) => HttpResponse::json("{\"ok\":true}".to_string(), false),
                Ok(Err(err_msg)) => HttpResponse::text(
                    500,
                    "Internal Server Error",
                    &err_msg,
                    false,
                ),
                Err(_) => HttpResponse::text(
                    500,
                    "Internal Server Error",
                    "500 Internal Server Error\n",
                    false,
                ),
            };
        }

        if decoded_path != "/api/telemetry" {
            return HttpResponse::method_not_allowed();
        }
        if declared_len > MAX_POST_BODY_BYTES {
            return HttpResponse::text(
                413,
                "Payload Too Large",
                "413 Payload Too Large\n",
                false,
            );
        }
        let Ok(body_str) = std::str::from_utf8(body_bytes) else {
            return HttpResponse::text(400, "Bad Request", "invalid utf-8 body\n", false);
        };
        let telemetry = Arc::clone(&state.telemetry);
        let body_owned = body_str.to_string();
        return match tokio::task::spawn_blocking(move || {
            telemetry.record_client_telemetry(&body_owned)
        })
        .await
        {
            Ok(Ok(())) => HttpResponse::json("{\"ok\":true}".to_string(), false),
            Ok(Err(reason)) => HttpResponse::text(400, "Bad Request", reason, false),
            Err(_) => HttpResponse::text(
                500,
                "Internal Server Error",
                "500 Internal Server Error\n",
                false,
            ),
        };
    }

    if decoded_path == "/api/health" {
        let body = format!(
            "{{\"ok\":true,\"rooms\":{},\"tick_hz\":{}}}",
            state.active_room_count(),
            state.config.tick_hz
        );
        return HttpResponse::json(body, head_only);
    }

    if decoded_path == "/api/stats" {
        let body = state
            .telemetry
            .stats_json(state.config.tick_hz, state.active_ws_clients());
        return HttpResponse::json(body, head_only);
    }

    if decoded_path == "/api/portraits" {
        let repo_root = state.repo_root.clone();
        let task = tokio::task::spawn_blocking(move || load_portraits_json(&repo_root));
        return match task.await {
            Ok(body) => HttpResponse::json(body, head_only),
            Err(_) => HttpResponse::text(500, "Internal Server Error", "500 Internal Server Error\n", head_only),
        };
    }

    if decoded_path == "/api/preferences" {
        let repo_root = state.repo_root.clone();
        let task = tokio::task::spawn_blocking(move || load_preferences_json(&repo_root));
        return match task.await {
            Ok(body) => HttpResponse::json(body, head_only),
            Err(_) => HttpResponse::text(
                500,
                "Internal Server Error",
                "500 Internal Server Error\n",
                head_only,
            ),
        };
    }

    if decoded_path == "/api/bots" {
        let repo_root = state.repo_root.clone();
        let task = tokio::task::spawn_blocking(move || crate::bots::bots_catalog_json(&repo_root));
        return match task.await {
            Ok(body) => HttpResponse::json(body, head_only),
            Err(_) => HttpResponse::text(
                500,
                "Internal Server Error",
                "500 Internal Server Error\n",
                head_only,
            ),
        };
    }

    if decoded_path == "/api/mods" {
        let repo_root = state.repo_root.clone();
        let task = tokio::task::spawn_blocking(move || crate::mods::mods_catalog_json(&repo_root));
        return match task.await {
            Ok(body) => HttpResponse::json(body, head_only),
            Err(_) => HttpResponse::text(
                500,
                "Internal Server Error",
                "500 Internal Server Error\n",
                head_only,
            ),
        };
    }

    if decoded_path == "/mods" || decoded_path.starts_with("/mods/") {
        let repo_root = state.repo_root.clone();
        let path_owned = decoded_path.clone();
        let task = tokio::task::spawn_blocking(move || serve_mod_asset(&repo_root, &path_owned, head_only));
        return match task.await {
            Ok(resp) => resp,
            Err(_) => HttpResponse::text(
                500,
                "Internal Server Error",
                "500 Internal Server Error\n",
                head_only,
            ),
        };
    }

    let Some(web_dir) = state.config.web_dir.clone() else {
        return HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only);
    };

    if has_forbidden_path_chars(&decoded_path) {
        return HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only);
    }

    let fetch = StaticFetch {
        head_only,
        // Loopback (the desktop shell, local play) gains nothing from compression.
        gzip: !is_loopback && accepts_gzip(header_str),
        if_none_match: header_value(header_str, "if-none-match").map(str::to_owned),
    };
    let task = tokio::task::spawn_blocking(move || serve_static_or_api(&web_dir, &decoded_path, &fetch));
    match task.await {
        Ok(resp) => resp,
        Err(_) => HttpResponse::text(
            500,
            "Internal Server Error",
            "500 Internal Server Error\n",
            head_only,
        ),
    }
}

/// How the browser asked for a static file.
#[derive(Clone, Debug, Default)]
struct StaticFetch {
    head_only: bool,
    /// Send a gzipped copy of text-like files and the wasm.
    gzip: bool,
    /// `If-None-Match` as sent; a match answers `304 Not Modified`.
    if_none_match: Option<String>,
}

fn header_value<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
    headers.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

fn accepts_gzip(headers: &str) -> bool {
    header_value(headers, "accept-encoding").is_some_and(|value| {
        value.split(',').any(|item| {
            let mut parts = item.split(';');
            let coding = parts.next().unwrap_or("").trim();
            let refused = parts.any(|p| {
                p.trim()
                    .strip_prefix("q=")
                    .and_then(|q| q.trim().parse::<f32>().ok())
                    .is_some_and(|q| q <= 0.0)
            });
            coding.eq_ignore_ascii_case("gzip") && !refused
        })
    })
}

fn serve_static_or_api(web_dir: &Path, decoded_path: &str, fetch: &StaticFetch) -> HttpResponse {
    let head_only = fetch.head_only;
    let Ok(web_root) = fs::canonicalize(web_dir) else {
        return HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only);
    };
    let repo_root = web_root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| web_root.clone());

    if decoded_path == "/api/replays" {
        let recorded_dir = repo_root.join("replays");
        let sample_dir = repo_root.join("sample_replays");
        let body = list_all_replays_json(&recorded_dir, &sample_dir);
        return HttpResponse::json(body, head_only);
    }

    if decoded_path == "/replays" || decoded_path.starts_with("/replays/") {
        let replays_dir = repo_root.join("replays");
        return serve_replay_from(&replays_dir, "/replays/", decoded_path, head_only);
    }

    if decoded_path == "/sample_replays" || decoded_path.starts_with("/sample_replays/") {
        let replays_dir = repo_root.join("sample_replays");
        return serve_replay_from(&replays_dir, "/sample_replays/", decoded_path, head_only);
    }

    if decoded_path == "/assets/skins" || decoded_path.starts_with("/assets/skins/") {
        let skins_root = repo_root
            .join("local_assets")
            .join("skins")
            .join("4399_original");
        let sub = decoded_path
            .strip_prefix("/assets/skins")
            .unwrap_or("")
            .trim_start_matches('/');
        return serve_file_under(&skins_root, sub, fetch);
    }

    if decoded_path == "/assets/sounds" || decoded_path.starts_with("/assets/sounds/") {
        let sounds_root = repo_root
            .join("local_assets")
            .join("sounds")
            .join("4399_original");
        let sub = decoded_path
            .strip_prefix("/assets/sounds")
            .unwrap_or("")
            .trim_start_matches('/');
        return serve_file_under(&sounds_root, sub, fetch);
    }

    let rel = decoded_path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    serve_file_under(&web_root, rel, fetch)
}

fn serve_mod_asset(repo_root: &Path, decoded_path: &str, head_only: bool) -> HttpResponse {
    match crate::mods::resolve_mod_asset_path(repo_root, decoded_path) {
        Ok(resolved) => {
            let (content_type, _) = mime_and_cache(&resolved);
            match fs::read(&resolved) {
                Ok(body) => HttpResponse {
                    status_code: 200,
                    reason: "OK",
                    content_type,
                    cache_control: CACHE_NO_CACHE,
                    extra_headers: String::new(),
                    body,
                    head_only,
                },
                Err(_) => HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only),
            }
        }
        Err(crate::mods::ModAssetError::Forbidden) => {
            HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only)
        }
        Err(crate::mods::ModAssetError::NotFound) => {
            HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only)
        }
    }
}

fn parse_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return percent_decode(v).ok();
            }
        }
    }
    None
}

fn serve_replay_from(
    replays_dir: &Path,
    prefix: &str,
    decoded_path: &str,
    head_only: bool,
) -> HttpResponse {
    let Some(sub) = decoded_path.strip_prefix(prefix) else {
        return HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only);
    };
    if sub.is_empty()
        || sub.contains('/')
        || sub.contains('\\')
        || sub.contains('\0')
        || sub.contains(':')
        || sub.contains("..")
        || sub == "."
        || !sub.to_ascii_lowercase().ends_with(".ttrep")
    {
        return HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only);
    }

    let Ok(base_canon) = fs::canonicalize(replays_dir) else {
        return HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only);
    };
    let candidate = base_canon.join(sub);
    let Ok(resolved) = fs::canonicalize(&candidate) else {
        return HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only);
    };
    if !resolved.starts_with(&base_canon) || resolved.parent() != Some(base_canon.as_path()) {
        return HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only);
    }
    if !resolved.is_file() {
        return HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only);
    }
    match fs::read(&resolved) {
        Ok(body) => HttpResponse {
            status_code: 200,
            reason: "OK",
            content_type: "application/octet-stream",
            cache_control: CACHE_NO_CACHE,
            extra_headers: String::new(),
            body,
            head_only,
        },
        Err(_) => HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only),
    }
}

fn serve_file_under(base_dir: &Path, rel_posix: &str, fetch: &StaticFetch) -> HttpResponse {
    let head_only = fetch.head_only;
    if rel_posix.is_empty() {
        return HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only);
    }
    let Some(candidate) = safe_join(base_dir, rel_posix) else {
        return HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only);
    };
    let Ok(base_canon) = fs::canonicalize(base_dir) else {
        return HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only);
    };
    let Ok(resolved) = fs::canonicalize(&candidate) else {
        return HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only);
    };
    if !resolved.starts_with(&base_canon) {
        return HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only);
    }
    let final_path = if resolved.is_dir() {
        let idx = resolved.join("index.html");
        match fs::canonicalize(&idx) {
            Ok(p) if p.starts_with(&base_canon) && p.is_file() => p,
            _ => return HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only),
        }
    } else if resolved.is_file() {
        resolved
    } else {
        return HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only);
    };

    let (content_type, cache_control) = mime_and_cache(&final_path);
    let compressible = is_compressible(&final_path);
    // The file's size and change time name this version of it.
    let version = fs::metadata(&final_path).ok().and_then(|meta| {
        let nanos = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
        Some((meta.len(), format!("{:x}-{:x}", meta.len(), nanos)))
    });
    let gzip = fetch.gzip
        && compressible
        && version.as_ref().is_some_and(|(len, _)| *len <= MAX_GZIP_SOURCE_BYTES);
    let mut extra_headers = String::new();
    if compressible {
        extra_headers.push_str("Vary: Accept-Encoding\r\n");
    }
    if let Some((_, tag)) = &version {
        if fetch.if_none_match.as_deref().is_some_and(|sent| etag_matches(sent, tag)) {
            let suffix = if gzip { "-gz" } else { "" };
            let _ = write!(extra_headers, "ETag: \"{tag}{suffix}\"\r\n");
            return HttpResponse {
                status_code: 304,
                reason: "Not Modified",
                content_type,
                cache_control,
                extra_headers,
                body: Vec::new(),
                head_only: true,
            };
        }
    }
    let Ok(raw) = fs::read(&final_path) else {
        return HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only);
    };
    let packed = match &version {
        Some((_, tag)) if gzip => gzipped(&final_path, tag, &raw),
        _ => None,
    };
    if let Some((_, tag)) = &version {
        let suffix = if packed.is_some() { "-gz" } else { "" };
        let _ = write!(extra_headers, "ETag: \"{tag}{suffix}\"\r\n");
    }
    if packed.is_some() {
        extra_headers.push_str("Content-Encoding: gzip\r\n");
    }
    HttpResponse {
        status_code: 200,
        reason: "OK",
        content_type,
        cache_control,
        extra_headers,
        body: packed.unwrap_or(raw),
        head_only,
    }
}

/// True if `If-None-Match` names this file version, plain or gzipped.
fn etag_matches(sent: &str, tag: &str) -> bool {
    sent.split(',').any(|item| {
        let item = item.trim();
        let item = item.strip_prefix("W/").unwrap_or(item).trim_matches('"');
        item == "*" || item == tag || item.strip_suffix("-gz") == Some(tag)
    })
}

fn is_compressible(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    matches!(ext.as_deref(), Some("html" | "htm" | "css" | "js" | "mjs" | "wasm" | "json" | "svg" | "wav"))
}

/// Gzipped copy of `raw`, made once per file version and kept in memory.
fn gzipped(path: &Path, tag: &str, raw: &[u8]) -> Option<Vec<u8>> {
    if let Ok(cache) = GZIP_CACHE.lock() {
        if let Some((cached_tag, body)) = cache.get(path) {
            if cached_tag == tag {
                return Some(body.clone());
            }
        }
    }
    let mut encoder = GzEncoder::new(Vec::with_capacity(raw.len() / 2), Compression::default());
    io::Write::write_all(&mut encoder, raw).ok()?;
    let packed = encoder.finish().ok()?;
    if let Ok(mut cache) = GZIP_CACHE.lock() {
        cache.insert(path.to_path_buf(), (tag.to_owned(), packed.clone()));
    }
    Some(packed)
}

fn safe_join(base_dir: &Path, rel_posix: &str) -> Option<PathBuf> {
    if has_forbidden_path_chars(rel_posix) {
        return None;
    }
    let mut path = base_dir.to_path_buf();
    for segment in rel_posix.split('/') {
        if segment.is_empty() {
            continue;
        }
        if segment == "." || segment == ".." || has_forbidden_path_chars(segment) {
            return None;
        }
        path.push(segment);
    }
    Some(path)
}

fn has_forbidden_path_chars(s: &str) -> bool {
    s.contains('\\')
        || s.contains('\0')
        || s.contains(':')
        || s.split('/').any(|seg| seg == ".." || seg == ".")
}

fn mime_and_cache(path: &Path) -> (&'static str, &'static str) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        // Always revalidated (ETag), so a rebuilt page, glue and wasm are never mixed.
        Some("html" | "htm") => ("text/html; charset=utf-8", CACHE_NO_CACHE),
        Some("css") => ("text/css; charset=utf-8", CACHE_NO_CACHE),
        Some("js" | "mjs") => ("text/javascript; charset=utf-8", CACHE_NO_CACHE),
        Some("wasm") => ("application/wasm", CACHE_NO_CACHE),
        Some("json") => ("application/json; charset=utf-8", CACHE_NO_CACHE),
        Some("png") => ("image/png", CACHE_STATIC_1D),
        Some("webp") => ("image/webp", CACHE_STATIC_1D),
        Some("jpg" | "jpeg") => ("image/jpeg", CACHE_STATIC_1D),
        Some("svg") => ("image/svg+xml", CACHE_STATIC_1D),
        Some("ico") => ("image/x-icon", CACHE_STATIC_1D),
        Some("wav") => ("audio/wav", CACHE_STATIC_1D),
        Some("mp3") => ("audio/mpeg", CACHE_STATIC_1D),
        Some("ogg") => ("audio/ogg", CACHE_STATIC_1D),
        Some("ttrep") => ("application/octet-stream", CACHE_NO_CACHE),
        _ => ("application/octet-stream", CACHE_NO_CACHE),
    }
}

fn contains_header_terminator(bytes: &[u8]) -> bool {
    find_header_terminator(bytes).is_some()
}

fn find_header_terminator(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|w| w == b"\r\n\r\n")
}

fn percent_decode(input: &str) -> Result<String, ()> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(());
            }
            let hi = hex_val(bytes[i + 1]).ok_or(())?;
            let lo = hex_val(bytes[i + 2]).ok_or(())?;
            let val = (hi << 4) | lo;
            if val == 0 {
                return Err(());
            }
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| ())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_encode_path_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

use crate::telemetry::push_json_escaped;

// ============================================================================
// /api/replays catalog
// ============================================================================

#[derive(Default)]
struct ReplayMeta {
    title: String,
    subtitle: String,
}

fn fallback_replay_title(filename: &str) -> String {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    let pretty: Vec<&str> = stem
        .split(['_', '-'])
        .filter(|part| !part.is_empty())
        .collect();
    if pretty.is_empty() {
        filename.to_string()
    } else {
        pretty.join(" ")
    }
}

fn strip_digest12_suffix(tag: &str) -> &str {
    if let Some((prefix, tail)) = tag.rsplit_once('_') {
        if !prefix.is_empty() && tail.len() == 12 && tail.bytes().all(|b| b.is_ascii_hexdigit()) {
            return prefix;
        }
    }
    tag
}

fn format_recorded_title(filename: &str) -> (String, String) {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    // Expected format: <13-digit ts_ms>_<3-digit seq>_<tag...>
    let parts: Vec<&str> = stem.splitn(3, '_').collect();
    if parts.len() == 3 && parts[0].len() >= 10 && parts[0].chars().all(|c| c.is_ascii_digit()) {
        let tag_pretty = strip_digest12_suffix(parts[2]).replace('_', " ");
        (format!("[本机] {tag_pretty}"), "自动录制".to_string())
    } else {
        (format!("[本机] {}", fallback_replay_title(filename)), "自动录制".to_string())
    }
}

fn list_all_replays_json(recorded_dir: &Path, sample_dir: &Path) -> String {
    let mut out = String::from("{\"replays\":[");
    let mut count = 0usize;

    // 1. Recently auto-recorded local/server replays (newest first, up to 30 displayed)
    if let Ok(rec_canon) = fs::canonicalize(recorded_dir) {
        if rec_canon.is_dir() {
            if let Ok(entries) = fs::read_dir(&rec_canon) {
                let mut rec_files: Vec<(String, u64)> = entries
                    .flatten()
                    .filter_map(|e| {
                        let name = e.file_name().to_string_lossy().into_owned();
                        if name.is_empty()
                            || name.starts_with('.')
                            || !name.to_ascii_lowercase().ends_with(".ttrep")
                        {
                            return None;
                        }
                        let resolved = fs::canonicalize(e.path()).ok()?;
                        if !resolved.starts_with(&rec_canon) || !resolved.is_file() {
                            return None;
                        }
                        let len = fs::metadata(&resolved).ok()?.len();
                        Some((name, len))
                    })
                    .collect();
                // Sort descending by timestamp-prefixed filename (newest first)
                rec_files.sort_by(|a, b| b.0.cmp(&a.0));
                for (fname, size_bytes) in rec_files.into_iter().take(30) {
                    if count > 0 {
                        out.push(',');
                    }
                    count += 1;
                    let (title, subtitle) = format_recorded_title(&fname);
                    let url = format!("/replays/{}", percent_encode_path_segment(&fname));
                    out.push_str("{\"file\":");
                    push_json_escaped(&mut out, &fname);
                    out.push_str(",\"title\":");
                    push_json_escaped(&mut out, &title);
                    out.push_str(",\"subtitle\":");
                    push_json_escaped(&mut out, &subtitle);
                    let _ = write!(out, ",\"size_bytes\":{size_bytes},\"url\":");
                    push_json_escaped(&mut out, &url);
                    out.push_str(",\"recorded\":true}");
                }
            }
        }
    }

    // 2. Built-in curated sample replays
    if let Ok(base_canon) = fs::canonicalize(sample_dir) {
        if base_canon.is_dir() {
            let (meta_by_file, manifest_order) = load_replay_manifest(&base_canon);
            let mut found: HashMap<String, u64> = HashMap::new();
            if let Ok(entries) = fs::read_dir(&base_canon) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.is_empty()
                        || name.starts_with('.')
                        || !name.to_ascii_lowercase().ends_with(".ttrep")
                    {
                        continue;
                    }
                    let Ok(resolved) = fs::canonicalize(entry.path()) else {
                        continue;
                    };
                    if !resolved.starts_with(&base_canon) || !resolved.is_file() {
                        continue;
                    }
                    if let Ok(md) = fs::metadata(&resolved) {
                        found.insert(name, md.len());
                    }
                }
            }

            let mut ordered_names: Vec<String> = Vec::with_capacity(found.len());
            let mut seen: HashSet<String> = HashSet::new();
            for fname in manifest_order {
                if found.contains_key(&fname) && seen.insert(fname.clone()) {
                    ordered_names.push(fname);
                }
            }
            let mut remaining: Vec<String> = found
                .keys()
                .filter(|k| !seen.contains(*k))
                .cloned()
                .collect();
            remaining.sort();
            ordered_names.extend(remaining);

            for fname in ordered_names {
                if count > 0 {
                    out.push(',');
                }
                count += 1;
                let meta = meta_by_file.get(&fname);
                let title = meta
                    .map(|m| m.title.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| fallback_replay_title(&fname));
                let subtitle = meta.map(|m| m.subtitle.as_str()).unwrap_or("");
                let size_bytes = found.get(&fname).copied().unwrap_or(0);
                let url = format!("/sample_replays/{}", percent_encode_path_segment(&fname));

                out.push_str("{\"file\":");
                push_json_escaped(&mut out, &fname);
                out.push_str(",\"title\":");
                push_json_escaped(&mut out, &title);
                out.push_str(",\"subtitle\":");
                push_json_escaped(&mut out, subtitle);
                let _ = write!(out, ",\"size_bytes\":{size_bytes},\"url\":");
                push_json_escaped(&mut out, &url);
                out.push_str(",\"recorded\":false}");
            }
        }
    }

    out.push_str("]}");
    out
}

fn load_replay_manifest(base_dir: &Path) -> (HashMap<String, ReplayMeta>, Vec<String>) {
    let manifest_path = base_dir.join("manifest.json");
    let Ok(raw) = fs::read_to_string(manifest_path) else {
        return (HashMap::new(), Vec::new());
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return (HashMap::new(), Vec::new());
    };

    let mut meta_by_file = HashMap::new();
    let mut order = Vec::new();

    let mut register = |fname: &str, entry: &serde_json::Value| {
        let trimmed = fname.trim();
        if trimmed.is_empty() {
            return;
        }
        let Some(key) = Path::new(trimmed).file_name().and_then(|s| s.to_str()) else {
            return;
        };
        if !key.to_ascii_lowercase().ends_with(".ttrep") {
            return;
        }
        let mut title = String::new();
        let mut subtitle = String::new();
        match entry {
            serde_json::Value::Object(map) => {
                if let Some(t) = json_str_any(map, &["title", "name"]) {
                    title = t.trim().to_string();
                }
                if let Some(s) = json_str_any(map, &["subtitle", "description", "desc"]) {
                    subtitle = s.trim().to_string();
                }
            }
            serde_json::Value::String(s) => {
                title = s.trim().to_string();
            }
            _ => {}
        }
        let key_owned = key.to_string();
        if !meta_by_file.contains_key(&key_owned) {
            order.push(key_owned.clone());
        }
        meta_by_file.insert(key_owned, ReplayMeta { title, subtitle });
    };

    match &value {
        serde_json::Value::Array(items) => {
            for item in items {
                if let serde_json::Value::Object(map) = item {
                    if let Some(fname) = json_str_any(map, &["file", "filename"]) {
                        register(fname, item);
                    }
                }
            }
        }
        serde_json::Value::Object(map) => {
            let list = ["replays", "entries", "items"]
                .into_iter()
                .find_map(|k| map.get(k).and_then(serde_json::Value::as_array));
            if let Some(items) = list {
                for item in items {
                    if let serde_json::Value::Object(obj) = item {
                        if let Some(fname) = json_str_any(obj, &["file", "filename"]) {
                            register(fname, item);
                        }
                    }
                }
            } else {
                for (k, v) in map {
                    register(k, v);
                }
            }
        }
        _ => {}
    }

    (meta_by_file, order)
}

fn json_str_any<'a>(
    map: &'a serde_json::Map<String, serde_json::Value>,
    keys: &[&str],
) -> Option<&'a str> {
    keys.iter()
        .find_map(|&wanted| map.get(wanted).and_then(serde_json::Value::as_str))
        .filter(|s| !s.is_empty())
}

// ============================================================================
// /api/preferences local persistence (for random-port WebView2 desktop shell)
// ============================================================================

fn validate_preferences_json_object(raw: &str) -> Result<&str, &'static str> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
        return Err("preferences body must be a JSON object\n");
    }
    match serde_json::from_str::<serde_json::Value>(trimmed) {
        Ok(serde_json::Value::Object(_)) => Ok(trimmed),
        _ => Err("invalid JSON object syntax\n"),
    }
}

fn load_preferences_json(repo_root: &Path) -> String {
    let _guard = PREFS_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prefs_path = repo_root.join("logs").join("preferences.json");
    if let Ok(raw) = fs::read_to_string(&prefs_path) {
        if let Ok(valid) = validate_preferences_json_object(&raw) {
            return valid.to_string();
        }
    }
    String::from("{}")
}

fn save_preferences_json(repo_root: &Path, json_object: &str) -> Result<(), String> {
    let _guard = PREFS_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let logs_dir = repo_root.join("logs");
    fs::create_dir_all(&logs_dir).map_err(|e| format!("create logs dir failed: {e}\n"))?;
    let target_path = logs_dir.join("preferences.json");
    let tmp_path = logs_dir.join("preferences.json.tmp");
    fs::write(&tmp_path, json_object.as_bytes())
        .map_err(|e| format!("write temp preferences failed: {e}\n"))?;
    if fs::rename(&tmp_path, &target_path).is_err() {
        fs::write(&target_path, json_object.as_bytes())
            .map_err(|e| format!("overwrite preferences failed: {e}\n"))?;
        let _ = fs::remove_file(&tmp_path);
    }
    Ok(())
}

// ============================================================================
// /api/portraits: side-card pictures of local seats, kept for the desktop shell
// ============================================================================

const PORTRAIT_SEATS: usize = 8;

fn portrait_path(repo_root: &Path, seat: u8) -> PathBuf {
    repo_root.join("logs").join("portraits").join(format!("seat{seat}.img"))
}

fn save_portrait(repo_root: &Path, seat: u8, bytes: &[u8]) -> Result<(), String> {
    let _guard = PREFS_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = portrait_path(repo_root, seat);
    if bytes.is_empty() {
        let _ = fs::remove_file(&path);
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("create portraits dir failed: {e}\n"))?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("write portrait failed: {e}\n"))?;
    if fs::rename(&tmp, &path).is_err() {
        fs::write(&path, bytes).map_err(|e| format!("overwrite portrait failed: {e}\n"))?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

/// `{"0":"<base64>",...}` for every saved seat picture.
fn load_portraits_json(repo_root: &Path) -> String {
    let _guard = PREFS_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = String::from("{");
    for seat in 0..PORTRAIT_SEATS as u8 {
        let Ok(bytes) = fs::read(portrait_path(repo_root, seat)) else {
            continue;
        };
        if !tank_net::portrait_bytes_ok(&bytes) {
            continue;
        }
        if out.len() > 1 {
            out.push(',');
        }
        let _ = write!(out, "\"{seat}\":\"{}\"", base64_encode(&bytes));
    }
    out.push('}');
    out
}

fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{spawn_server, ServerConfig};
    use std::net::SocketAddr;
    use std::time::{SystemTime, UNIX_EPOCH};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    // Synthetic-IP loopback-policy tests do not use a live TCP listener.
    async fn build_http_response(raw: &[u8], state: &ServerState, peer_ip: IpAddr) -> HttpResponse {
        build_http_response_at(raw, state, peer_ip, 4399).await
    }

    async fn send_raw_http(addr: SocketAddr, req: &[u8]) -> (u16, String, String) {
        let mut stream = TcpStream::connect(addr).await.expect("connect test HTTP");
        let mut adjusted=req.to_vec();
        if let Some(end)=find_header_terminator(req).map(|n|n+4) { let head=String::from_utf8_lossy(&req[..end]).replace("Host: 127.0.0.1\r\n",&format!("Host: {}\r\n",addr)).replace("Host: localhost\r\n",&format!("Host: localhost:{}\r\n",addr.port())); adjusted=[head.as_bytes(),&req[end..]].concat(); }
        // One request per connection here; read_to_end below needs the server to hang up.
        if let Some(end) = find_header_terminator(&adjusted) {
            adjusted.splice(end + 2..end + 2, b"Connection: close\r\n".iter().copied());
        }
        stream.write_all(&adjusted).await.expect("write HTTP request");
        let mut raw_resp = Vec::new();
        stream
            .read_to_end(&mut raw_resp)
            .await
            .expect("read HTTP response");
        let hdr_end = find_header_terminator(&raw_resp).expect("HTTP header terminator");
        let headers = String::from_utf8_lossy(&raw_resp[..hdr_end]).into_owned();
        let body = String::from_utf8_lossy(&raw_resp[hdr_end + 4..]).into_owned();
        let status_code = headers
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .expect("HTTP status code");
        (status_code, headers, body)
    }

    /// Read one response off a connection that stays open, by its `Content-Length`.
    async fn read_one_response(stream: &mut TcpStream, with_body: bool) -> (String, Vec<u8>) {
        let mut head = Vec::new();
        while find_header_terminator(&head).is_none() {
            let byte = stream.read_u8().await.expect("response head");
            head.push(byte);
        }
        let head = String::from_utf8(head).expect("utf-8 head");
        let len = head
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .map_or(0, |v| v.trim().parse::<usize>().expect("length"));
        let mut body = vec![0u8; if with_body { len } else { 0 }];
        stream.read_exact(&mut body).await.expect("response body");
        (head, body)
    }

    #[tokio::test]
    async fn browser_connections_are_reused_until_close_and_can_upgrade_to_websocket() {
        let root = std::env::temp_dir().join(format!(
            "keepalive-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        let web = root.join("web");
        fs::create_dir_all(&web).unwrap();
        fs::write(web.join("index.html"), "<p>hello</p>").unwrap();
        fs::write(web.join("a.js"), "export const a = 1;").unwrap();
        let srv = spawn_server(ServerConfig {
            bind_addr: "127.0.0.1:0".into(),
            web_dir: Some(web),
            ..ServerConfig::default()
        })
        .await
        .unwrap();
        let addr = srv.local_addr();
        let get = |path: &str, extra: &str| format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\n{extra}\r\n");

        // Several files, one after another and two sent back to back, all on one connection.
        let mut conn = TcpStream::connect(addr).await.unwrap();
        conn.write_all(get("/index.html", "").as_bytes()).await.unwrap();
        let (head, body) = read_one_response(&mut conn, true).await;
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        assert!(head.contains("Keep-Alive: timeout=5\r\n") && !head.contains("Connection: close"), "{head}");
        assert_eq!(body, b"<p>hello</p>");
        let etag = head.lines().find_map(|l| l.strip_prefix("ETag: ")).unwrap().to_owned();
        let pair = get("/a.js", "") + &format!("HEAD /index.html HTTP/1.1\r\nHost: {addr}\r\n\r\n");
        conn.write_all(pair.as_bytes()).await.unwrap();
        let (head, body) = read_one_response(&mut conn, true).await;
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        assert_eq!(body, b"export const a = 1;");
        let (head, _) = read_one_response(&mut conn, false).await;
        assert!(head.starts_with("HTTP/1.1 200") && head.contains("Content-Length: 12\r\n"), "{head}");
        conn.write_all(get("/index.html", &format!("If-None-Match: {etag}\r\n")).as_bytes()).await.unwrap();
        let (head, body) = read_one_response(&mut conn, true).await;
        assert!(head.starts_with("HTTP/1.1 304"), "{head}");
        assert!(body.is_empty());

        // `Connection: close` gets one more answer, then the server hangs up.
        conn.write_all(get("/a.js", "Connection: close\r\n").as_bytes()).await.unwrap();
        let (head, _) = read_one_response(&mut conn, true).await;
        assert!(head.contains("Connection: close\r\n"), "{head}");
        let mut rest = Vec::new();
        conn.read_to_end(&mut rest).await.unwrap();
        assert!(rest.is_empty());

        // HTTP/1.0 is answered once and closed.
        let mut old = TcpStream::connect(addr).await.unwrap();
        old.write_all(b"GET /a.js HTTP/1.0\r\n\r\n").await.unwrap();
        let mut raw = Vec::new();
        old.read_to_end(&mut raw).await.unwrap();
        assert!(String::from_utf8_lossy(&raw).contains("Connection: close\r\n"));

        // A WebSocket upgrade after a file on the same connection still reaches the game server.
        let mut conn = TcpStream::connect(addr).await.unwrap();
        conn.write_all(get("/index.html", "").as_bytes()).await.unwrap();
        let (head, _) = read_one_response(&mut conn, true).await;
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        let (ws, resp) = tokio_tungstenite::client_async(format!("ws://{addr}/ws"), conn)
            .await
            .expect("upgrade on a reused connection");
        assert_eq!(resp.status().as_u16(), 101);
        drop(ws);

        srv.shutdown().await;
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_plain_http11_requests_keep_the_connection() {
        assert!(wants_keep_alive(b"GET / HTTP/1.1\r\nHost: a"));
        assert!(wants_keep_alive(b"POST /x HTTP/1.1\r\nContent-Length: 3"));
        assert!(wants_keep_alive(b"GET / HTTP/1.1\r\nConnection: keep-alive"));
        assert!(!wants_keep_alive(b"GET / HTTP/1.0\r\nConnection: keep-alive"));
        assert!(!wants_keep_alive(b"GET / HTTP/1.1\r\nConnection: Keep-Alive, Close"));
        assert!(!wants_keep_alive(b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked"));
        assert!(!wants_keep_alive(b"POST /x HTTP/1.1\r\nContent-Length: 3\r\nContent-Length: 3"));
        assert!(!wants_keep_alive(b"POST /x HTTP/1.1\r\nContent-Length: 3x"));
    }

    fn header_of<'a>(resp: &'a HttpResponse, name: &str) -> Option<&'a str> {
        resp.extra_headers.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    #[tokio::test]
    async fn lan_browsers_get_gzip_and_304_while_loopback_gets_plain_bytes() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("tank_gzip_test_{}_{nanos}", std::process::id()));
        let web = root.join("web");
        fs::create_dir_all(web.join("pkg")).expect("create temp web dir");
        let wasm: Vec<u8> = b"\0asm".iter().copied().chain((0..40_000u32).map(|i| (i % 17) as u8)).collect();
        fs::write(web.join("pkg").join("game_bg.wasm"), &wasm).expect("write wasm");
        fs::write(web.join("pic.png"), [0x89u8, b'P', b'N', b'G', 1, 2, 3]).expect("write png");
        let state = ServerState::new(ServerConfig {
            bind_addr: "0.0.0.0:0".to_string(),
            web_dir: Some(web),
            ..ServerConfig::default()
        });
        let lan: IpAddr = "192.168.10.57".parse().unwrap();
        let loopback: IpAddr = "127.0.0.1".parse().unwrap();
        let get = |extra: &str, path: &str| format!("GET {path} HTTP/1.1\r\nHost: 192.168.10.2\r\n{extra}\r\n");

        let packed = build_http_response(get("Accept-Encoding: gzip, deflate, br\r\n", "/pkg/game_bg.wasm").as_bytes(), &state, lan).await;
        assert_eq!(packed.status_code, 200);
        assert_eq!(packed.cache_control, CACHE_NO_CACHE);
        assert_eq!(header_of(&packed, "content-encoding"), Some("gzip"));
        assert_eq!(header_of(&packed, "vary"), Some("Accept-Encoding"));
        assert!(packed.body.len() < wasm.len() / 4, "{} bytes", packed.body.len());
        let mut unpacked = Vec::new();
        io::Read::read_to_end(&mut flate2::read::GzDecoder::new(packed.body.as_slice()), &mut unpacked).expect("valid gzip");
        assert_eq!(unpacked, wasm);
        let etag = header_of(&packed, "etag").expect("etag").to_owned();
        assert!(etag.ends_with("-gz\""), "{etag}");

        // Second visit: same version, so nothing is sent again.
        let again = build_http_response(get(&format!("Accept-Encoding: gzip\r\nIf-None-Match: {etag}\r\n"), "/pkg/game_bg.wasm").as_bytes(), &state, lan).await;
        assert_eq!(again.status_code, 304);
        assert!(again.body.is_empty());

        // `gzip;q=0` and no Accept-Encoding both mean plain bytes.
        for extra in ["Accept-Encoding: gzip;q=0\r\n", ""] {
            let plain = build_http_response(get(extra, "/pkg/game_bg.wasm").as_bytes(), &state, lan).await;
            assert_eq!(plain.body, wasm);
            assert_eq!(header_of(&plain, "content-encoding"), None);
        }
        // Loopback (desktop shell) skips compression; pictures are never recompressed.
        let local = build_http_response(get("Accept-Encoding: gzip\r\n", "/pkg/game_bg.wasm").as_bytes(), &state, loopback).await;
        assert_eq!(local.body, wasm);
        let png = build_http_response(get("Accept-Encoding: gzip\r\n", "/pic.png").as_bytes(), &state, lan).await;
        assert_eq!(header_of(&png, "content-encoding"), None);
        assert_eq!(header_of(&png, "vary"), None);
        assert!(header_of(&png, "etag").is_some());

        assert!(etag_matches("W/\"a-1\", \"b-2-gz\"", "b-2"));
        assert!(etag_matches("*", "b-2"));
        assert!(!etag_matches("\"b-22\"", "b-2"));
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn api_preferences_get_default_atomic_post_utf8_roundtrip_and_rejects_invalid_json() {
        let unique_nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_root = std::env::temp_dir().join(format!(
            "tank_prefs_http_test_{}_{}",
            std::process::id(),
            unique_nanos
        ));
        let temp_web = temp_root.join("web");
        fs::create_dir_all(&temp_web).expect("create temp web dir");

        let srv = spawn_server(ServerConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            web_dir: Some(temp_web),
            ..ServerConfig::default()
        })
        .await
        .expect("spawn test server");
        let addr = srv.local_addr();

        // 1. Initial GET /api/preferences before file exists returns 200 `{}` with no-store cache header.
        let (code, hdrs, body) = send_raw_http(
            addr,
            b"GET /api/preferences HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body, "{}");
        assert!(hdrs
            .to_ascii_lowercase()
            .contains("content-type: application/json; charset=utf-8"));
        assert!(hdrs
            .to_ascii_lowercase()
            .contains("cache-control: no-cache, no-store, must-revalidate"));

        // 2. POST /api/preferences with Chinese nickname, keybinds, and audio volume persists atomically.
        let saved_payload = r#"{"nickname":"猫猫驾驶员","volume":0.64,"muted":false,"mouseMode":"classic","keys":{"p1Fire":"Space","restart":"KeyR"}}"#;
        let post_req = format!(
            "POST /api/preferences HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            saved_payload.len(),
            saved_payload
        );
        let (post_code, _, post_body) = send_raw_http(addr, post_req.as_bytes()).await;
        assert_eq!(post_code, 200);
        assert_eq!(post_body, "{\"ok\":true}");
        assert!(temp_root.join("logs").join("preferences.json").is_file());

        // 3. Subsequent GET & HEAD /api/preferences read back the exact persisted UTF-8 JSON.
        let (get2_code, _, get2_body) = send_raw_http(
            addr,
            b"GET /api/preferences HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert_eq!(get2_code, 200);
        assert_eq!(get2_body, saved_payload);

        let (head_code, _, head_body) = send_raw_http(
            addr,
            b"HEAD /api/preferences HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert_eq!(head_code, 200);
        assert!(head_body.is_empty());

        // 4. Invalid non-JSON garbage and non-object JSON must return 400 Bad Request without corrupting disk.
        let garbage = "not valid json {{{";
        let bad_req = format!(
            "POST /api/preferences HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{}",
            garbage.len(),
            garbage
        );
        let (bad_code, _, _) = send_raw_http(addr, bad_req.as_bytes()).await;
        assert_eq!(bad_code, 400);

        let arr_body = "[1,2,3]";
        let arr_req = format!(
            "POST /api/preferences HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{}",
            arr_body.len(),
            arr_body
        );
        let (arr_code, _, _) = send_raw_http(addr, arr_req.as_bytes()).await;
        assert_eq!(arr_code, 400);

        // 5. Oversized payload (> 8 KiB) returns 413 Payload Too Large.
        let huge = format!("{{\"pad\":\"{}\"}}", "x".repeat(MAX_POST_BODY_BYTES + 64));
        let huge_req = format!(
            "POST /api/preferences HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{}",
            huge.len(),
            huge
        );
        let (huge_code, _, _) = send_raw_http(addr, huge_req.as_bytes()).await;
        assert_eq!(huge_code, 413);

        // Original saved JSON remains completely intact after rejected requests.
        let (get3_code, _, get3_body) = send_raw_http(
            addr,
            b"GET /api/preferences HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert_eq!(get3_code, 200);
        assert_eq!(get3_body, saved_payload);

        srv.shutdown().await;
        let _ = fs::remove_dir_all(&temp_root);
    }

    fn make_sample_ttrep_bytes(seed: u64) -> Vec<u8> {
        let mut battle = tank_core::Battle::new_random_round(
            2,
            tank_core::BattleSettings::default(),
            None,
            seed,
        )
        .expect("new_random_round");
        let mut rec = tank_core::RoundRecorder::start(
            &battle,
            seed,
            None,
            vec!["P1".to_string(), "Laika".to_string()],
        );
        let mut hits = Vec::new();
        for _ in 0..8 {
            battle
                .step_into(
                    &[
                        tank_core::TankInput {
                            forward: true,
                            ..tank_core::TankInput::default()
                        },
                        tank_core::TankInput::default(),
                    ],
                    &mut hits,
                )
                .expect("step battle");
            rec.record_tick_inputs(&[0x01, 0x00]);
        }
        rec.build_replay(1)
            .expect("build replay")
            .encode()
            .expect("encode replay")
    }

    #[tokio::test]
    async fn loopback_guard_blocks_remote_preferences_and_replay_save_while_keeping_public_routes_open() {
        let unique_nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_root = std::env::temp_dir().join(format!(
            "tank_loopback_guard_test_{}_{}",
            std::process::id(),
            unique_nanos
        ));
        let temp_web = temp_root.join("web");
        fs::create_dir_all(&temp_web).expect("create temp web dir");
        fs::write(temp_web.join("index.html"), b"<!doctype html><title>ok</title>")
            .expect("write temp index.html");

        let state = ServerState::new(ServerConfig {
            bind_addr: "0.0.0.0:0".to_string(),
            web_dir: Some(temp_web),
            ..ServerConfig::default()
        });

        let lan_peer: IpAddr = "192.168.10.57".parse().unwrap();
        let mapped_lan_peer: IpAddr = "::ffff:192.168.10.57".parse().unwrap();
        let v4_loopback: IpAddr = "127.0.0.1".parse().unwrap();
        let v6_loopback: IpAddr = "::1".parse().unwrap();
        let mapped_loopback: IpAddr = "::ffff:127.0.0.1".parse().unwrap();

        assert!(!is_loopback_ip(lan_peer));
        assert!(!is_loopback_ip(mapped_lan_peer));
        assert!(is_loopback_ip(v4_loopback));
        assert!(is_loopback_ip(v6_loopback));
        assert!(is_loopback_ip(mapped_loopback));

        let ttrep = make_sample_ttrep_bytes(0x4399_7777);
        let prefs_body = r#"{"nickname":"RemoteIntruder","volume":1.0}"#;

        for remote_ip in [lan_peer, mapped_lan_peer] {
            // 1) GET /api/preferences -> 403
            let r_get = build_http_response(
                b"GET /api/preferences HTTP/1.1\r\nHost: 192.168.10.57\r\n\r\n",
                &state,
                remote_ip,
            )
            .await;
            assert_eq!(r_get.status_code, 403);

            // 2) HEAD /api/preferences -> 403 (head_only = true)
            let r_head = build_http_response(
                b"HEAD /api/preferences HTTP/1.1\r\nHost: 192.168.10.57\r\n\r\n",
                &state,
                remote_ip,
            )
            .await;
            assert_eq!(r_head.status_code, 403);
            assert!(r_head.head_only);

            // 3) POST /api/preferences -> 403 and does NOT write preferences.json
            let post_prefs = format!(
                "POST /api/preferences HTTP/1.1\r\nHost: 192.168.10.57\r\nContent-Length: {}\r\n\r\n{}",
                prefs_body.len(),
                prefs_body
            );
            let r_post_prefs =
                build_http_response(post_prefs.as_bytes(), &state, remote_ip).await;
            assert_eq!(r_post_prefs.status_code, 403);

            // 4) POST /api/replays/save -> 403 and does NOT write replays/*.ttrep
            let mut post_rep = format!(
                "POST /api/replays/save?tag=remote_pwn HTTP/1.1\r\nHost: 192.168.10.57\r\nContent-Length: {}\r\n\r\n",
                ttrep.len()
            )
            .into_bytes();
            post_rep.extend_from_slice(&ttrep);
            let r_post_rep = build_http_response(&post_rep, &state, remote_ip).await;
            assert_eq!(r_post_rep.status_code, 403);
        }

        assert!(
            !temp_root.join("logs").join("preferences.json").exists(),
            "non-loopback requests must never create or modify preferences.json"
        );
        assert!(
            !temp_root.join("replays").exists(),
            "non-loopback requests must never create replays directory or .ttrep files"
        );

        // Public endpoints remain accessible from non-loopback peers (192.168.10.57).
        for pub_get in [
            "GET / HTTP/1.1\r\nHost: 192.168.10.57\r\n\r\n",
            "GET /api/health HTTP/1.1\r\nHost: 192.168.10.57\r\n\r\n",
            "GET /api/stats HTTP/1.1\r\nHost: 192.168.10.57\r\n\r\n",
            "GET /api/bots HTTP/1.1\r\nHost: 192.168.10.57\r\n\r\n",
            "GET /api/mods HTTP/1.1\r\nHost: 192.168.10.57\r\n\r\n",
            "GET /api/replays HTTP/1.1\r\nHost: 192.168.10.57\r\n\r\n",
        ] {
            let resp = build_http_response(pub_get.as_bytes(), &state, lan_peer).await;
            assert_eq!(resp.status_code, 200, "public route failed: {pub_get}");
        }
        let tel_payload = r#"{"event":"ping"}"#;
        let tel_req = format!(
            "POST /api/telemetry HTTP/1.1\r\nHost: 192.168.10.57\r\nContent-Length: {}\r\n\r\n{}",
            tel_payload.len(),
            tel_payload
        );
        let tel_resp = build_http_response(tel_req.as_bytes(), &state, lan_peer).await;
        assert_eq!(tel_resp.status_code, 403);

        // Loopback IPv6 (`::1`) and IPv4 (`127.0.0.1`) succeed with 200 on both endpoints,
        // and even after loopback persists preferences.json, remote `192.168.10.57` still cannot read or overwrite it!
        let local_prefs = r#"{"nickname":"LocalOwner","volume":0.5}"#;
        let local_post = format!(
            "POST /api/preferences HTTP/1.1\r\nHost: localhost:4399\r\nContent-Length: {}\r\n\r\n{}",
            local_prefs.len(),
            local_prefs
        );
        let ok_post = build_http_response(local_post.as_bytes(), &state, v6_loopback).await;
        assert_eq!(ok_post.status_code, 200);

        let deny_overwrite = format!(
            "POST /api/preferences HTTP/1.1\r\nHost: 192.168.10.57\r\nContent-Length: {}\r\n\r\n{}",
            prefs_body.len(),
            prefs_body
        );
        assert_eq!(
            build_http_response(deny_overwrite.as_bytes(), &state, lan_peer)
                .await
                .status_code,
            403
        );
        assert_eq!(
            build_http_response(
                b"GET /api/preferences HTTP/1.1\r\nHost: 192.168.10.57\r\n\r\n",
                &state,
                lan_peer
            )
            .await
            .status_code,
            403
        );
        let ok_get = build_http_response(
            b"GET /api/preferences HTTP/1.1\r\nHost: 127.0.0.1:4399\r\n\r\n",
            &state,
            v4_loopback,
        )
        .await;
        assert_eq!(ok_get.status_code, 200);
        assert_eq!(String::from_utf8(ok_get.body).unwrap(), local_prefs);

        let _ = fs::remove_dir_all(&temp_root);
    }

    #[tokio::test]
    async fn portraits_are_kept_for_loopback_only() {
        let temp_root = std::env::temp_dir().join(format!("tank_portrait_api_{}_{}", std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
        let temp_web = temp_root.join("web");
        fs::create_dir_all(&temp_web).unwrap();
        fs::write(temp_web.join("index.html"), b"<!doctype html>").unwrap();
        let state = ServerState::new(ServerConfig {
            bind_addr: "0.0.0.0:0".to_string(),
            web_dir: Some(temp_web),
            ..ServerConfig::default()
        });
        let local: IpAddr = "127.0.0.1".parse().unwrap();
        let lan: IpAddr = "192.168.10.57".parse().unwrap();
        let post = |seat: &str, host: &str, body: &[u8]| {
            let mut req = format!("POST /api/portraits/{seat} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
            req.extend_from_slice(body);
            req
        };
        let jpeg = tank_net::stand_in_jpeg(144, 192, 4);
        assert_eq!(build_http_response(&post("2", "192.168.10.57", &jpeg), &state, lan).await.status_code, 403);
        assert_eq!(build_http_response(&post("2", "127.0.0.1:4399", b"GIF89a"), &state, local).await.status_code, 400);
        let huge = tank_net::stand_in_jpeg(u16::MAX, u16::MAX, 4);
        assert_eq!(build_http_response(&post("2", "127.0.0.1:4399", &huge), &state, local).await.status_code, 400);
        assert_eq!(build_http_response(&post("8", "127.0.0.1:4399", &jpeg), &state, local).await.status_code, 404);
        assert_eq!(build_http_response(&post("2", "127.0.0.1:4399", &jpeg), &state, local).await.status_code, 200);
        let get = b"GET /api/portraits HTTP/1.1\r\nHost: 127.0.0.1:4399\r\n\r\n";
        let got = build_http_response(get, &state, local).await;
        assert_eq!(String::from_utf8(got.body).unwrap(), format!(r#"{{"2":"{}"}}"#, base64_encode(&jpeg)));
        let lan_get = b"GET /api/portraits HTTP/1.1\r\nHost: 192.168.10.57\r\n\r\n";
        assert_eq!(build_http_response(lan_get, &state, lan).await.status_code, 403);
        assert_eq!(build_http_response(&post("2", "127.0.0.1:4399", b""), &state, local).await.status_code, 200);
        assert_eq!(build_http_response(get, &state, local).await.body, b"{}");
        let _ = fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn local_storage_api_authority_contract() {
        for authority in ["localhost:4399", "127.0.0.1:4399", "[::1]:4399"] {
            assert!(loopback_authority(authority,4399));
        }
        assert!(!loopback_authority("test.invalid:4399",4399));
        assert!(!loopback_authority("localhost:80",4399));
        assert!(!local_host_allowed("GET / HTTP/1.1",4399));
    }

    #[test]
    fn t611_origin_canonical_default_port_and_duplicate_header() {
        for host in ["127.0.0.1", "localhost", "[::1]"] {
            let header = format!("GET / HTTP/1.1\r\nOrigin: http://{host}");
            assert!(local_origin_allowed(&header, 80));
            assert!(!local_origin_allowed(&header, 8080));
            assert!(!local_origin_allowed(&format!("{header}\r\nOrigin: http://{host}"), 80));
        }
    }

    #[tokio::test]
    async fn t611_local_origin_and_long_replay_on_random_listen_port() {
        let root = std::env::temp_dir().join(format!(
            "t611-origin-{}-{:?}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let web = root.join("web");
        fs::create_dir_all(&web).unwrap();
        let srv = spawn_server(ServerConfig {
            bind_addr: "127.0.0.1:0".into(),
            web_dir: Some(web),
            ..ServerConfig::default()
        })
        .await
        .unwrap();
        let addr = srv.local_addr();
        let port = addr.port();
        let mut replay = tank_core::TtrepReplay::decode(&make_sample_ttrep_bytes(4399)).unwrap();
        replay.total_ticks = 36_000;
        replay.inputs.resize(
            replay.total_ticks as usize * usize::from(replay.tank_count),
            0,
        );
        replay.tick_actions = (0..replay.total_ticks)
            .map(|tick| tank_core::ReplayTickAction {
                tick,
                kind: tank_core::ReplayActionKind::MouseAim {
                    slot: 0,
                    x: (tick % 700) as f32,
                    y: (tick % 400) as f32,
                },
            })
            .collect();
        let data = replay.encode().unwrap();
        assert!(data.len() > 512 * 1024 && data.len() < MAX_REPLAY_UPLOAD_BYTES);
        for (origin, expected) in [
            (Some("http://evil.example".into()), 403),
            (
                Some(format!("http://localhost:{}", port.saturating_sub(1))),
                403,
            ),
            (Some(format!("http://127.0.0.1:{port}")), 200),
            (Some(format!("http://localhost:{port}")), 200),
            (Some(format!("http://[::1]:{port}")), 200),
            (None, 200),
        ] {
            let hdr = origin
                .map(|o| format!("Origin: {o}\r\n"))
                .unwrap_or_default();
            for (path, body) in [
                ("/api/preferences", &b"{}"[..]),
                ("/api/replays/save", data.as_slice()),
            ] {
                let mut req = format!(
                    "POST {path} HTTP/1.1\r\nHost: localhost\r\n{hdr}Content-Length: {}\r\n\r\n",
                    body.len()
                )
                .into_bytes();
                req.extend_from_slice(body);
                let (code, _, _) = send_raw_http(addr, &req).await;
                assert_eq!(code, expected, "{path} / {hdr}");
            }
        }
        let saved = fs::read_dir(root.join("replays"))
            .unwrap().flatten().find(|entry|entry.path().is_file()).unwrap()
            .path();
        assert_eq!(fs::read(saved).unwrap(), data);
        srv.shutdown().await;
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn loopback_replay_save_deduplicates_identical_ttrep_bytes_idempotently() {
        let unique_nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_root = std::env::temp_dir().join(format!(
            "tank_replay_dedup_test_{}_{}",
            std::process::id(),
            unique_nanos
        ));
        let temp_web = temp_root.join("web");
        fs::create_dir_all(&temp_web).expect("create temp web dir");

        let srv = spawn_server(ServerConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            web_dir: Some(temp_web),
            ..ServerConfig::default()
        })
        .await
        .expect("spawn loopback server");
        let addr = srv.local_addr();

        let dir = temp_root.join("replays");
        fs::create_dir_all(&dir).unwrap();
        let manual = make_sample_ttrep_bytes(555);
        for i in 0..100 {
            fs::write(dir.join(format!("zzz_{i}.ttrep")), &manual).unwrap();
        }
        let ttrep_a = make_sample_ttrep_bytes(0x4399_0001);
        let mut req1 = format!(
            "POST /api/replays/save?tag=local_1v1_r1 HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n",
            ttrep_a.len()
        )
        .into_bytes();
        req1.extend_from_slice(&ttrep_a);

        let (code1, _, body1) = send_raw_http(addr, &req1).await;
        assert_eq!(code1, 200);
        let json1: serde_json::Value = serde_json::from_str(&body1).unwrap();
        let file1 = json1["file"].as_str().unwrap().to_string();
        assert!(file1.ends_with(".ttrep"));
        assert_eq!(json1["ok"], true);
        assert_eq!(fs::read(dir.join(&file1)).unwrap(), ttrep_a);
        let req = format!("GET {} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",json1["url"].as_str().unwrap());
        assert_eq!(send_raw_http(addr, req.as_bytes()).await.0, 200);

        // Retry uploading the exact same .ttrep bytes (even with a different tag query from outbox retry):
        // must return 200 with the exact same deduplicated filename and NOT create a second file!
        let mut req2 = format!(
            "POST /api/replays/save?tag=outbox_retry HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n",
            ttrep_a.len()
        )
        .into_bytes();
        req2.extend_from_slice(&ttrep_a);
        let (code2, _, body2) = send_raw_http(addr, &req2).await;
        assert_eq!(code2, 200);
        let json2: serde_json::Value = serde_json::from_str(&body2).unwrap();
        let file2 = json2["file"].as_str().unwrap().to_string();
        assert_eq!(file2, file1, "duplicate upload must return identical filename");

        let count_ttrep = || -> usize {
            fs::read_dir(temp_root.join("replays"))
                .expect("read replays dir")
                .flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .ends_with(".ttrep")
                })
                .count()
        };
        assert_eq!(count_ttrep(), 101, "one managed file plus 100 manual files");

        // Uploading a distinct replay creates a second file as expected.
        let ttrep_b = make_sample_ttrep_bytes(0x4399_0002);
        let mut req3 = format!(
            "POST /api/replays/save?tag=local_1v1_r2 HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n",
            ttrep_b.len()
        )
        .into_bytes();
        req3.extend_from_slice(&ttrep_b);
        let (code3, _, body3) = send_raw_http(addr, &req3).await;
        assert_eq!(code3, 200);
        let json3: serde_json::Value = serde_json::from_str(&body3).unwrap();
        let file3 = json3["file"].as_str().unwrap().to_string();
        assert_ne!(file3, file1);
        assert_eq!(count_ttrep(), 102);
        for seed in 1000..1100 {
            let bytes = make_sample_ttrep_bytes(seed);
            let name = crate::telemetry::save_recorded_replay(&temp_root, "auto", &bytes).unwrap();
            assert_eq!(fs::read(dir.join(name)).unwrap(), bytes);
        }
        assert_eq!(count_ttrep(), 200);
        for i in 0..100 {
            assert_eq!(fs::read(dir.join(format!("zzz_{i}.ttrep"))).unwrap(), manual);
        }

        srv.shutdown().await;
        let _ = fs::remove_dir_all(&temp_root);
    }
}
