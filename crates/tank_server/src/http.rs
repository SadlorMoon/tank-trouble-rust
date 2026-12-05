//! Zero-dependency HTTP/1.1 static file & API server for single-port HTTP + WebSocket serving.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::ServerState;

const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_POST_BODY_BYTES: usize = 8 * 1024;
const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(5);
const HTTP_WRITE_TIMEOUT: Duration = Duration::from_secs(30);

const CACHE_NO_STORE: &str = "no-cache, no-store, must-revalidate";
const CACHE_STATIC_1D: &str = "public, max-age=86400";
const CACHE_NO_CACHE: &str = "no-cache";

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

/// Serve a single non-WebSocket HTTP/1.1 connection (`GET` / `HEAD`) and close cleanly.
pub(crate) async fn handle_http_connection(stream: TcpStream, state: Arc<ServerState>) {
    let raw_req = match timeout(HTTP_READ_TIMEOUT, read_http_request(&stream)).await {
        Ok(Ok(bytes)) if !bytes.is_empty() => bytes,
        _ => return,
    };

    let response = build_http_response(&raw_req, &state).await;
    let _ = timeout(HTTP_WRITE_TIMEOUT, write_response(&stream, &response)).await;
}

struct HttpResponse {
    status_code: u16,
    reason: &'static str,
    content_type: &'static str,
    cache_control: &'static str,
    extra_headers: &'static str,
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
            extra_headers: "",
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
            extra_headers: "Allow: GET, HEAD, POST\r\n",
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
            extra_headers: "",
            body: body.into_bytes(),
            head_only,
        }
    }
}

async fn read_http_request(stream: &TcpStream) -> io::Result<Vec<u8>> {
    let max_total = MAX_HTTP_HEADER_BYTES + MAX_POST_BODY_BYTES;
    let mut req = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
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
                        if content_len > MAX_POST_BODY_BYTES {
                            // Truncate safely; handler will reject 413.
                            expected_total = Some(body_start + MAX_POST_BODY_BYTES + 1);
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

async fn write_response(stream: &TcpStream, resp: &HttpResponse) -> io::Result<()> {
    let mut header = String::with_capacity(256);
    let _ = write!(
        header,
        "HTTP/1.1 {} {}\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: {}\r\n\
         X-Content-Type-Options: nosniff\r\n\
         {}\
         Connection: close\r\n\r\n",
        resp.status_code,
        resp.reason,
        resp.content_type,
        resp.body.len(),
        resp.cache_control,
        resp.extra_headers,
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

async fn build_http_response(raw_req: &[u8], state: &ServerState) -> HttpResponse {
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

    let raw_path = target.split('?').next().unwrap_or("/");
    let Ok(decoded_path) = percent_decode(raw_path) else {
        return HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only);
    };
    if !decoded_path.starts_with('/') {
        return HttpResponse::text(400, "Bad Request", "400 Bad Request\n", head_only);
    }

    if is_post {
        if decoded_path != "/api/telemetry" {
            return HttpResponse::method_not_allowed();
        }
        let declared_len = parse_content_length(&raw_req[..header_end]);
        if declared_len > MAX_POST_BODY_BYTES {
            return HttpResponse::text(
                413,
                "Payload Too Large",
                "413 Payload Too Large\n",
                false,
            );
        }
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

    let Some(web_dir) = state.config.web_dir.clone() else {
        return HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only);
    };

    if has_forbidden_path_chars(&decoded_path) {
        return HttpResponse::text(403, "Forbidden", "403 Forbidden\n", head_only);
    }

    let task = tokio::task::spawn_blocking(move || serve_static_or_api(&web_dir, &decoded_path, head_only));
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

fn serve_static_or_api(web_dir: &Path, decoded_path: &str, head_only: bool) -> HttpResponse {
    let Ok(web_root) = fs::canonicalize(web_dir) else {
        return HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only);
    };
    let repo_root = web_root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| web_root.clone());

    if decoded_path == "/api/replays" {
        let replays_dir = repo_root.join("sample_replays");
        let body = list_sample_replays_json(&replays_dir);
        return HttpResponse::json(body, head_only);
    }

    if decoded_path == "/sample_replays" || decoded_path.starts_with("/sample_replays/") {
        let replays_dir = repo_root.join("sample_replays");
        return serve_sample_replay(&replays_dir, decoded_path, head_only);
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
        return serve_file_under(&skins_root, sub, head_only);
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
        return serve_file_under(&sounds_root, sub, head_only);
    }

    let rel = decoded_path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    serve_file_under(&web_root, rel, head_only)
}

fn serve_sample_replay(replays_dir: &Path, decoded_path: &str, head_only: bool) -> HttpResponse {
    let Some(sub) = decoded_path.strip_prefix("/sample_replays/") else {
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
            extra_headers: "",
            body,
            head_only,
        },
        Err(_) => HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only),
    }
}

fn serve_file_under(base_dir: &Path, rel_posix: &str, head_only: bool) -> HttpResponse {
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
    match fs::read(&final_path) {
        Ok(body) => HttpResponse {
            status_code: 200,
            reason: "OK",
            content_type,
            cache_control,
            extra_headers: "",
            body,
            head_only,
        },
        Err(_) => HttpResponse::text(404, "Not Found", "404 Not Found\n", head_only),
    }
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
        Some("html" | "htm") => ("text/html; charset=utf-8", CACHE_NO_STORE),
        Some("css") => ("text/css; charset=utf-8", CACHE_NO_STORE),
        Some("js" | "mjs") => ("text/javascript; charset=utf-8", CACHE_NO_STORE),
        Some("wasm") => ("application/wasm", CACHE_NO_STORE),
        Some("json") => ("application/json; charset=utf-8", CACHE_NO_CACHE),
        Some("png") => ("image/png", CACHE_STATIC_1D),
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

fn push_json_escaped(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

// ============================================================================
// /api/replays catalog (parity with web/serve.py)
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

fn list_sample_replays_json(replays_dir: &Path) -> String {
    let Ok(base_canon) = fs::canonicalize(replays_dir) else {
        return "{\"replays\":[]}".to_string();
    };
    if !base_canon.is_dir() {
        return "{\"replays\":[]}".to_string();
    }

    let (meta_by_file, manifest_order) = load_replay_manifest(&base_canon);
    let mut found: HashMap<String, u64> = HashMap::new();
    let Ok(entries) = fs::read_dir(&base_canon) else {
        return "{\"replays\":[]}".to_string();
    };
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

    let mut out = String::from("{\"replays\":[");
    for (idx, fname) in ordered_names.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let meta = meta_by_file.get(fname);
        let title = meta
            .map(|m| m.title.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| fallback_replay_title(fname));
        let subtitle = meta.map(|m| m.subtitle.as_str()).unwrap_or("");
        let size_bytes = found.get(fname).copied().unwrap_or(0);
        let url = format!("/sample_replays/{}", percent_encode_path_segment(fname));

        out.push_str("{\"file\":");
        push_json_escaped(&mut out, fname);
        out.push_str(",\"title\":");
        push_json_escaped(&mut out, &title);
        out.push_str(",\"subtitle\":");
        push_json_escaped(&mut out, subtitle);
        let _ = write!(out, ",\"size_bytes\":{size_bytes},\"url\":");
        push_json_escaped(&mut out, &url);
        out.push('}');
    }
    out.push_str("]}");
    out
}

fn load_replay_manifest(base_dir: &Path) -> (HashMap<String, ReplayMeta>, Vec<String>) {
    let manifest_path = base_dir.join("manifest.json");
    let Ok(raw) = fs::read_to_string(manifest_path) else {
        return (HashMap::new(), Vec::new());
    };
    let Ok(value) = parse_json(&raw) else {
        return (HashMap::new(), Vec::new());
    };

    let mut meta_by_file = HashMap::new();
    let mut order = Vec::new();

    let mut register = |fname: &str, entry: &JsonValue| {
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
            JsonValue::Object(map) => {
                if let Some(t) = json_str_any(map, &["title", "name"]) {
                    title = t.trim().to_string();
                }
                if let Some(s) = json_str_any(map, &["subtitle", "description", "desc"]) {
                    subtitle = s.trim().to_string();
                }
            }
            JsonValue::String(s) => {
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
        JsonValue::Array(items) => {
            for item in items {
                if let JsonValue::Object(map) = item {
                    if let Some(fname) = json_str_any(map, &["file", "filename"]) {
                        register(fname, item);
                    }
                }
            }
        }
        JsonValue::Object(map) => {
            let list = map
                .iter()
                .find(|(k, _)| matches!(k.as_str(), "replays" | "entries" | "items"))
                .and_then(|(_, v)| match v {
                    JsonValue::Array(arr) => Some(arr),
                    _ => None,
                });
            if let Some(items) = list {
                for item in items {
                    if let JsonValue::Object(obj) = item {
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

fn json_str_any<'a>(map: &'a [(String, JsonValue)], keys: &[&str]) -> Option<&'a str> {
    for &wanted in keys {
        if let Some((_, JsonValue::String(s))) = map.iter().find(|(k, _)| k == wanted) {
            if !s.is_empty() {
                return Some(s.as_str());
            }
        }
    }
    None
}

// Minimal RFC-8259 JSON parser (zero external dependencies) for reading sample_replays/manifest.json.
enum JsonValue {
    Null,
    Bool,
    Number,
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

fn parse_json(input: &str) -> Result<JsonValue, ()> {
    let mut p = JsonParser {
        bytes: input.as_bytes(),
        pos: 0,
    };
    let val = p.parse_value()?;
    p.skip_ws();
    if p.pos == p.bytes.len() {
        Ok(val)
    } else {
        Err(())
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\n' | b'\r' | b'\t')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<JsonValue, ()> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b't') => self.expect(b"true").map(|()| JsonValue::Bool),
            Some(b'f') => self.expect(b"false").map(|()| JsonValue::Bool),
            Some(b'n') => self.expect(b"null").map(|()| JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_number().map(|()| JsonValue::Number),
            _ => Err(()),
        }
    }

    fn expect(&mut self, lit: &[u8]) -> Result<(), ()> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(())
        }
    }

    fn parse_number(&mut self) -> Result<(), ()> {
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(());
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let frac = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == frac {
                return Err(());
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp {
                return Err(());
            }
        }
        Ok(())
    }

    fn parse_string(&mut self) -> Result<String, ()> {
        if self.peek() != Some(b'"') {
            return Err(());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                if self.pos >= self.bytes.len() {
                    return Err(());
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let cp = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&cp) {
                            if self.bytes[self.pos..].starts_with(b"\\u") {
                                self.pos += 2;
                                let lo = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&lo) {
                                    return Err(());
                                }
                                let combined = 0x10000
                                    + (((u32::from(cp) - 0xD800) << 10)
                                        | (u32::from(lo) - 0xDC00));
                                let ch = char::from_u32(combined).ok_or(())?;
                                out.push(ch);
                            } else {
                                return Err(());
                            }
                        } else {
                            let ch = char::from_u32(u32::from(cp)).ok_or(())?;
                            out.push(ch);
                        }
                    }
                    _ => return Err(()),
                }
            } else if b < 0x20 {
                return Err(());
            } else {
                let rest = std::str::from_utf8(&self.bytes[self.pos..]).map_err(|_| ())?;
                let ch = rest.chars().next().ok_or(())?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(())
    }

    fn parse_hex4(&mut self) -> Result<u16, ()> {
        if self.pos + 4 > self.bytes.len() {
            return Err(());
        }
        let mut val = 0u16;
        for _ in 0..4 {
            let d = hex_val(self.bytes[self.pos]).ok_or(())?;
            val = (val << 4) | u16::from(d);
            self.pos += 1;
        }
        Ok(val)
    }

    fn parse_array(&mut self) -> Result<JsonValue, ()> {
        self.pos += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                _ => return Err(()),
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, ()> {
        self.pos += 1;
        self.skip_ws();
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(());
            }
            self.pos += 1;
            let val = self.parse_value()?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(entries));
                }
                _ => return Err(()),
            }
        }
    }
}
