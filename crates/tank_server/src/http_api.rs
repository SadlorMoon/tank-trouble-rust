//! Lightweight zero-extra-crate HTTP/1.1 REST API & Replay Hub for `tank_server`.
//!
//! Coexists on the exact same TCP port as WebSocket traffic via initial-byte peeking.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tank_arena::replay_io::ArenaReplay;
use tank_core::{MazeSymmetry, TankId, TeamPingKind};
use tank_ladder::{
    LadderSnapshot, LadderStore, ReplaySummary, TrackId, VerifiedReplayResult, VerifyReplayRequest,
    VerifyReplayResponse,
};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

/// Maximum allowed HTTP request header section size (16 KiB).
const MAX_HEADER_BYTES: usize = 16 * 1024;
/// Maximum allowed HTTP request body size (2 MiB).
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Maximum time to wait for the initial bytes on a newly accepted TCP socket.
const PEEK_TIMEOUT: Duration = Duration::from_secs(2);
/// Overall timeout for reading an HTTP/1.1 request.
const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(10);
/// Overall timeout for writing an HTTP/1.1 response.
const HTTP_WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// Validate a replay identifier strictly against path traversal.
/// Only ASCII alphanumeric characters, `_`, and `-` are allowed (1..=128 bytes).
pub fn is_valid_replay_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Sanitize an arbitrary string into a safe replay ID segment (`[A-Za-z0-9_-]`).
pub fn sanitize_id_segment(raw: &str, fallback: &str, max_len: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_len));
    let mut prev_underscore = false;
    for ch in raw.chars() {
        if out.len() >= max_len {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '-' {
            out.push(ch);
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

/// Inspect raw HTTP request head bytes to determine whether the connection requests a WebSocket upgrade.
pub fn is_websocket_upgrade_head(head: &[u8]) -> bool {
    let limit = find_header_end(head).unwrap_or(head.len());
    let text = String::from_utf8_lossy(&head[..limit]);
    for line in text.lines().skip(1) {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("upgrade")
                && value.to_ascii_lowercase().contains("websocket")
            {
                return true;
            }
        }
    }
    false
}

/// Peek the initial bytes on a newly accepted `TcpStream` without consuming them.
///
/// Returns:
/// - `Ok(None)` if the peer closed the connection before sending any bytes.
/// - `Ok(Some(true))` if the request contains `Upgrade: websocket` (case-insensitive).
/// - `Ok(Some(false))` for plain HTTP/1.1 requests.
pub async fn peek_is_websocket(stream: &TcpStream) -> io::Result<Option<bool>> {
    let mut buf = [0u8; 4096];
    let n = match timeout(PEEK_TIMEOUT, stream.peek(&mut buf)).await {
        Ok(res) => res?,
        Err(_) => {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "timed out waiting for initial HTTP request bytes",
            ));
        }
    };
    if n == 0 {
        return Ok(None);
    }
    if is_websocket_upgrade_head(&buf[..n]) {
        return Ok(Some(true));
    }
    if find_header_end(&buf[..n]).is_some() {
        return Ok(Some(false));
    }

    // In case a client split its HTTP headers across multiple TCP segments, allow a brief window
    // for the remaining header bytes to arrive before committing to HTTP vs WebSocket.
    let deadline = Instant::now() + Duration::from_millis(50);
    let mut last_n = n;
    while Instant::now() < deadline && last_n < buf.len() {
        sleep(Duration::from_millis(5)).await;
        match stream.peek(&mut buf).await {
            Ok(0) => return Ok(None),
            Ok(cur) => {
                last_n = cur;
                if is_websocket_upgrade_head(&buf[..cur]) {
                    return Ok(Some(true));
                }
                if find_header_end(&buf[..cur]).is_some() {
                    return Ok(Some(false));
                }
            }
            Err(err) => return Err(err),
        }
    }

    Ok(Some(is_websocket_upgrade_head(&buf[..last_n])))
}

struct ReplayStoreState {
    summaries: Vec<ReplaySummary>,
    memory_contents: HashMap<String, String>,
}

/// Thread-safe store backing the ladder snapshot and replay hub (`ladder.json` + `replays/*.ttrep`).
pub struct ReplayHub {
    ladder_path: Option<PathBuf>,
    replay_dir: Option<PathBuf>,
    ladder: Mutex<LadderStore>,
    replays: Mutex<ReplayStoreState>,
}

impl ReplayHub {
    /// Initialize a `ReplayHub`. When `data_dir` is `Some`, loads `ladder.json` and scans
    /// `replays/*.ttrep`; when `None`, runs purely in memory (ideal for tests).
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        let ladder_path = data_dir.as_ref().map(|d| d.join("ladder.json"));
        let replay_dir = data_dir.as_ref().map(|d| d.join("replays"));
        let ladder = match &ladder_path {
            Some(path) => LadderStore::load_or_default(path),
            None => LadderStore::new_seeded(),
        };
        let hub = Self {
            ladder_path,
            replay_dir,
            ladder: Mutex::new(ladder),
            replays: Mutex::new(ReplayStoreState {
                summaries: Vec::new(),
                memory_contents: HashMap::new(),
            }),
        };
        hub.sync_disk_replays();
        hub
    }

    pub fn replay_dir(&self) -> Option<&Path> {
        self.replay_dir.as_deref()
    }

    pub fn ladder_path(&self) -> Option<&Path> {
        self.ladder_path.as_deref()
    }

    /// Return the current ladder snapshot, optionally filtered to a single track.
    pub fn ladder_snapshot(&self, track_filter: Option<TrackId>) -> LadderSnapshot {
        let guard = self.ladder.lock().expect("ladder mutex poisoned");
        let mut snap = guard.snapshot().clone();
        if let Some(track) = track_filter {
            snap.players.retain(|p| p.track == track);
            snap.recent_matches.retain(|m| m.track == track);
        }
        snap
    }

    /// Return the number of currently indexed replays (syncing any files present in `replay_dir`).
    pub fn replay_count(&self) -> usize {
        self.sync_disk_replays();
        let guard = self.replays.lock().expect("replays mutex poisoned");
        guard.summaries.len()
    }

    /// List all stored replays, newest first (including pre-existing `.ttrep` files in `replay_dir`).
    pub fn list_replays(&self) -> Vec<ReplaySummary> {
        self.sync_disk_replays();
        let guard = self.replays.lock().expect("replays mutex poisoned");
        guard.summaries.clone()
    }

    /// Read raw `.ttrep` text for a strictly validated replay ID.
    pub fn read_replay_text(&self, id: &str) -> Result<Option<String>, String> {
        if !is_valid_replay_id(id) {
            return Err("invalid replay id".to_string());
        }
        if let Some(dir) = &self.replay_dir {
            let path = dir.join(format!("{id}.ttrep"));
            match fs::read_to_string(&path) {
                Ok(text) => return Ok(Some(text)),
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(format!("failed to read replay file: {err}")),
            }
        }
        let guard = self.replays.lock().expect("replays mutex poisoned");
        Ok(guard.memory_contents.get(id).cloned())
    }

    /// Persist an `ArenaReplay` produced by a live room match and index it as the newest replay.
    pub fn store_arena_replay(
        &self,
        id: String,
        track: TrackId,
        scores: Vec<u64>,
        checksum_hex: String,
        replay: &ArenaReplay,
    ) -> Result<ReplaySummary, String> {
        if !is_valid_replay_id(&id) {
            return Err(format!("invalid replay id: '{id}'"));
        }
        let filename = format!("{id}.ttrep");
        let (bytes, mem_text) = if let Some(dir) = &self.replay_dir {
            fs::create_dir_all(dir)
                .map_err(|e| format!("failed to create replay_dir '{}': {e}", dir.display()))?;
            let path = dir.join(&filename);
            replay.save_to_file(&path)?;
            let len = fs::metadata(&path).map(|m| m.len() as usize).unwrap_or(0);
            (len, None)
        } else {
            let text = format_arena_replay(replay);
            let len = text.len();
            (len, Some(text))
        };

        let summary = ReplaySummary {
            id: id.clone(),
            filename,
            track,
            participants: replay.bot_names.clone(),
            scores,
            total_ticks: replay.tick_count(),
            verified_checksum: checksum_hex,
            bytes,
        };

        let mut guard = self.replays.lock().expect("replays mutex poisoned");
        if let Some(text) = mem_text {
            guard.memory_contents.insert(id.clone(), text);
        }
        guard.summaries.retain(|s| s.id != id);
        guard.summaries.insert(0, summary.clone());
        Ok(summary)
    }

    /// Save a verified replay upload to disk/memory, record it in the ladder store, and index it.
    pub fn record_verified_upload(
        &self,
        req: &VerifyReplayRequest,
        verification: VerifiedReplayResult,
    ) -> Result<VerifyReplayResponse, String> {
        if !verification.valid || !req.record_to_ladder {
            return Ok(VerifyReplayResponse {
                verification,
                recorded_match: None,
                replay_id: None,
            });
        }

        let base_id = if let Some(raw_name) = req.replay_name.as_deref() {
            let stripped = raw_name.strip_suffix(".ttrep").unwrap_or(raw_name);
            sanitize_id_segment(stripped, "verified", 64)
        } else {
            let short_hash = sanitize_id_segment(
                &verification
                    .final_checksum
                    .chars()
                    .take(8)
                    .collect::<String>(),
                "00000000",
                16,
            );
            format!("verified_{}_{}", unix_now_secs(), short_hash)
        };

        let replay_id = self.allocate_unique_replay_id(&base_id);
        let filename = format!("{replay_id}.ttrep");

        if let Some(dir) = &self.replay_dir {
            fs::create_dir_all(dir)
                .map_err(|e| format!("failed to create replay_dir '{}': {e}", dir.display()))?;
            let path = dir.join(&filename);
            fs::write(&path, &req.ttrep_text)
                .map_err(|e| format!("failed to write replay '{}': {e}", path.display()))?;
        }

        let recorded_match = {
            let mut ladder = self.ladder.lock().expect("ladder mutex poisoned");
            let record =
                ladder.record_verified_replay(req.track, &verification, Some(filename.clone()))?;
            if let Some(path) = &self.ladder_path {
                ladder
                    .save(path)
                    .map_err(|e| format!("failed to persist ladder.json: {e}"))?;
            }
            record
        };

        let summary = ReplaySummary {
            id: replay_id.clone(),
            filename,
            track: req.track,
            participants: verification.participants.clone(),
            scores: verification.scores.clone(),
            total_ticks: verification.total_ticks,
            verified_checksum: verification.final_checksum.clone(),
            bytes: req.ttrep_text.len(),
        };

        {
            let mut guard = self.replays.lock().expect("replays mutex poisoned");
            if self.replay_dir.is_none() {
                guard
                    .memory_contents
                    .insert(replay_id.clone(), req.ttrep_text.clone());
            }
            guard.summaries.retain(|s| s.id != replay_id);
            guard.summaries.insert(0, summary);
        }

        Ok(VerifyReplayResponse {
            verification,
            recorded_match: Some(recorded_match),
            replay_id: Some(replay_id),
        })
    }

    fn allocate_unique_replay_id(&self, base: &str) -> String {
        let guard = self.replays.lock().expect("replays mutex poisoned");
        let exists = |candidate: &str| {
            guard.summaries.iter().any(|s| s.id == candidate)
                || guard.memory_contents.contains_key(candidate)
                || self
                    .replay_dir
                    .as_ref()
                    .is_some_and(|dir| dir.join(format!("{candidate}.ttrep")).exists())
        };
        if !exists(base) {
            return base.to_string();
        }
        for suffix in 2..=10_000u32 {
            let candidate = format!("{base}_{suffix}");
            if candidate.len() <= 128 && !exists(&candidate) {
                return candidate;
            }
        }
        format!("verified_{}", unix_now_secs())
    }

    /// Scan `replay_dir` for any pre-existing or externally created `.ttrep` files and merge them
    /// into the in-memory index without clobbering richer metadata for already-indexed replays.
    pub fn sync_disk_replays(&self) {
        let Some(dir) = &self.replay_dir else {
            return;
        };
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };

        // Snapshot ladder match metadata keyed by replay filename so pre-existing replays inherit
        // their verified scores, track, and checksum if recorded in ladder.json.
        let ladder_meta: HashMap<String, (TrackId, Vec<u64>, String)> = {
            let guard = self.ladder.lock().expect("ladder mutex poisoned");
            guard
                .snapshot()
                .recent_matches
                .iter()
                .filter_map(|m| {
                    m.replay_file.as_ref().map(|file| {
                        (
                            file.clone(),
                            (m.track, m.scores.clone(), m.verified_checksum.clone()),
                        )
                    })
                })
                .collect()
        };

        let mut disk_files: Vec<(u128, String, PathBuf, usize)> = Vec::new();
        let mut disk_ids: HashSet<String> = HashSet::new();

        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("ttrep") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_valid_replay_id(stem) {
                continue;
            }
            let meta = entry.metadata().ok();
            let bytes = meta.as_ref().map_or(0, |m| m.len() as usize);
            let modified_nanos = meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            disk_ids.insert(stem.to_string());
            disk_files.push((modified_nanos, stem.to_string(), path, bytes));
        }

        // Sort newest first (modified time descending, then stem descending for deterministic ties).
        disk_files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

        let mut guard = self.replays.lock().expect("replays mutex poisoned");
        let ReplayStoreState {
            summaries,
            memory_contents,
        } = &mut *guard;
        summaries.retain(|s| disk_ids.contains(&s.id) || memory_contents.contains_key(&s.id));

        let existing_ids: HashSet<String> = summaries.iter().map(|s| s.id.clone()).collect();
        let mut newly_discovered: Vec<ReplaySummary> = Vec::new();

        for (_, stem, path, bytes) in disk_files {
            if existing_ids.contains(&stem) {
                continue;
            }
            let filename = format!("{stem}.ttrep");
            let parsed = ArenaReplay::load_from_file(&path).ok();
            let (participants, total_ticks, has_teams, tank_count) = match &parsed {
                Some(r) => (
                    r.bot_names.clone(),
                    r.tick_count(),
                    r.teams.iter().any(Option::is_some),
                    r.tank_count,
                ),
                None => (Vec::new(), 0, false, 0),
            };
            let (track, scores, verified_checksum) =
                if let Some((t, s, c)) = ladder_meta.get(&filename) {
                    (*t, s.clone(), c.clone())
                } else {
                    let inferred_track = if has_teams {
                        TrackId::TeamArena
                    } else {
                        TrackId::CodeBotFfa
                    };
                    let checksum = infer_checksum_from_stem(&stem).unwrap_or_default();
                    (inferred_track, vec![0; tank_count], checksum)
                };

            newly_discovered.push(ReplaySummary {
                id: stem,
                filename,
                track,
                participants,
                scores,
                total_ticks,
                verified_checksum,
                bytes,
            });
        }

        if !newly_discovered.is_empty() {
            newly_discovered.append(summaries);
            *summaries = newly_discovered;
        }
    }
}

fn infer_checksum_from_stem(stem: &str) -> Option<String> {
    let last = stem.rsplit('_').next()?;
    if (8..=16).contains(&last.len()) && last.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(last.to_ascii_lowercase())
    } else {
        None
    }
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn symmetry_tag(sym: MazeSymmetry) -> &'static str {
    match sym {
        MazeSymmetry::None => "none",
        MazeSymmetry::MirrorX => "mirrorx",
        MazeSymmetry::Point180 => "point180",
    }
}

fn ping_kind_tag(kind: TeamPingKind) -> (&'static str, Option<TankId>) {
    match kind {
        TeamPingKind::Focus { target } => ("focus", Some(target)),
        TeamPingKind::HoldLine => ("hold_line", None),
        TeamPingKind::TakeCrate => ("take_crate", None),
        TeamPingKind::MineWarning => ("mine_warning", None),
        TeamPingKind::Retreat => ("retreat", None),
    }
}

/// Format an `ArenaReplay` into `TTREP_V1` text for in-memory storage (matching `ArenaReplay::save_to_file`).
fn format_arena_replay(replay: &ArenaReplay) -> String {
    let mut out = String::with_capacity(256 + replay.frames.len() * 2);
    let _ = writeln!(out, "TTREP_V1");
    let _ = writeln!(out, "seed={}", replay.seed);
    let _ = writeln!(out, "tanks={}", replay.tank_count);
    let _ = writeln!(
        out,
        "maze={}x{}:{}",
        replay.maze.width,
        replay.maze.height,
        u8::from(replay.maze.open_dead_ends)
    );
    let _ = writeln!(out, "bots={}", replay.bot_names.join(","));
    if replay.teams.iter().any(Option::is_some) {
        out.push_str("teams=");
        for (idx, team) in replay.teams.iter().take(replay.tank_count).enumerate() {
            if idx > 0 {
                out.push(',');
            }
            let _ = write!(out, "{}", team.unwrap_or(0));
        }
        out.push('\n');
    }
    if replay.lives_per_tank != 1 {
        let _ = writeln!(out, "lives={}", replay.lives_per_tank);
    }
    if replay.symmetry != MazeSymmetry::None {
        let _ = writeln!(out, "symmetry={}", symmetry_tag(replay.symmetry));
    }
    if replay.airdrop_enabled {
        let _ = writeln!(out, "airdrop=1");
    }
    if let Some(storm) = replay.storm_start_tick {
        let _ = writeln!(out, "storm={storm}");
    }
    if let Some(limit) = replay.mine_limit_per_tank {
        let _ = writeln!(out, "mine_limit={limit}");
    }
    if let Some(ttl) = replay.mine_ttl_ticks {
        let _ = writeln!(out, "mine_ttl={ttl}");
    }
    if !replay.pings.is_empty() {
        out.push_str("pings=");
        for (idx, ev) in replay.pings.iter().enumerate() {
            if idx > 0 {
                out.push(';');
            }
            let (tag, target) = ping_kind_tag(ev.ping.kind);
            let target_s = target.map_or(-1_isize, |t| t as isize);
            let _ = write!(
                out,
                "{}:{}:{}:{}:{}:{:.2}:{:.2}:{}",
                ev.frame_index,
                ev.ping.sender,
                ev.ping.team,
                tag,
                target_s,
                ev.ping.position.x,
                ev.ping.position.y,
                ev.ping.tick
            );
        }
        out.push('\n');
    }
    out.push_str("hex=");
    for &b in &replay.frames {
        let _ = write!(out, "{b:02x}");
    }
    out.push('\n');
    out
}

// ============================================================================
// Minimal HTTP/1.1 Parser, Router & Writer
// ============================================================================

struct HttpRequest {
    method: String,
    target: String,
    body: Vec<u8>,
}

enum ReadRequestError {
    Io(io::Error),
    BadRequest(&'static str),
    PayloadTooLarge,
}

struct HttpResponse {
    status: u16,
    reason: &'static str,
    content_type: Option<&'static str>,
    body: Vec<u8>,
}

#[derive(Serialize)]
struct HealthBody {
    ok: bool,
    rooms: usize,
    replays: usize,
}

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

impl HttpResponse {
    fn no_content() -> Self {
        Self {
            status: 204,
            reason: "No Content",
            content_type: None,
            body: Vec::new(),
        }
    }

    fn text(status: u16, reason: &'static str, body: String) -> Self {
        Self {
            status,
            reason,
            content_type: Some("text/plain; charset=utf-8"),
            body: body.into_bytes(),
        }
    }

    fn json<T: Serialize>(status: u16, reason: &'static str, value: &T) -> Self {
        match serde_json::to_vec(value) {
            Ok(body) => Self {
                status,
                reason,
                content_type: Some("application/json; charset=utf-8"),
                body,
            },
            Err(err) => Self {
                status: 500,
                reason: "Internal Server Error",
                content_type: Some("application/json; charset=utf-8"),
                body: format!("{{\"error\":\"serialization failed: {err}\"}}").into_bytes(),
            },
        }
    }

    fn error(status: u16, reason: &'static str, message: impl Into<String>) -> Self {
        Self::json(
            status,
            reason,
            &ErrorBody {
                error: message.into(),
            },
        )
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut head = String::with_capacity(256);
        let _ = write!(
            head,
            "HTTP/1.1 {} {}\r\n\
             Access-Control-Allow-Origin: *\r\n\
             Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
             Access-Control-Allow-Headers: Content-Type\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n",
            self.status,
            self.reason,
            self.body.len()
        );
        if let Some(ct) = self.content_type {
            let _ = write!(head, "Content-Type: {ct}\r\n");
        }
        head.push_str("\r\n");

        let mut raw = head.into_bytes();
        raw.extend_from_slice(&self.body);
        raw
    }
}

/// Handle a single plain HTTP/1.1 connection on the shared server socket.
pub async fn handle_http_connection<F>(
    stream: TcpStream,
    peer_addr: SocketAddr,
    hub: Arc<ReplayHub>,
    room_count_fn: F,
    verbose: bool,
) where
    F: Fn() -> usize,
{
    let response = match timeout(HTTP_READ_TIMEOUT, read_http_request(&stream)).await {
        Ok(Ok(req)) => route_http_request(req, hub, room_count_fn).await,
        Ok(Err(ReadRequestError::BadRequest(msg))) => {
            HttpResponse::error(400, "Bad Request", msg)
        }
        Ok(Err(ReadRequestError::PayloadTooLarge)) => HttpResponse::error(
            413,
            "Payload Too Large",
            "request body exceeds 2 MiB limit",
        ),
        Ok(Err(ReadRequestError::Io(err))) => {
            if verbose {
                eprintln!("[tank_server][http] read error from {peer_addr}: {err}");
            }
            return;
        }
        Err(_) => HttpResponse::error(408, "Request Timeout", "request timed out"),
    };

    let bytes = response.to_bytes();
    if let Err(err) = timeout(HTTP_WRITE_TIMEOUT, write_all_stream(&stream, &bytes)).await {
        if verbose {
            eprintln!("[tank_server][http] write timeout to {peer_addr}: {err}");
        }
    }
}

async fn route_http_request<F>(
    req: HttpRequest,
    hub: Arc<ReplayHub>,
    room_count_fn: F,
) -> HttpResponse
where
    F: Fn() -> usize,
{
    if req.method.eq_ignore_ascii_case("OPTIONS") {
        return HttpResponse::no_content();
    }

    let (path, query) = match req.target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (req.target.as_str(), None),
    };

    match (req.method.as_str(), path) {
        ("GET", "/api/health") => {
            let body = HealthBody {
                ok: true,
                rooms: room_count_fn(),
                replays: hub.replay_count(),
            };
            HttpResponse::json(200, "OK", &body)
        }
        ("GET", "/api/ladder") => {
            let track_filter = match query.and_then(|q| query_param(q, "track")) {
                Some(raw) if !raw.is_empty() && !raw.eq_ignore_ascii_case("all") => {
                    match TrackId::from_slug(&raw) {
                        Some(track) => Some(track),
                        None => {
                            return HttpResponse::error(
                                400,
                                "Bad Request",
                                format!("unknown track filter: '{raw}'"),
                            );
                        }
                    }
                }
                _ => None,
            };
            let snapshot: LadderSnapshot = hub.ladder_snapshot(track_filter);
            HttpResponse::json(200, "OK", &snapshot)
        }
        ("GET", "/api/replays") => {
            let list = hub.list_replays();
            HttpResponse::json(200, "OK", &list)
        }
        ("GET", p) if p.starts_with("/api/replays/") => {
            let id = &p["/api/replays/".len()..];
            if !is_valid_replay_id(id) {
                return HttpResponse::error(
                    400,
                    "Bad Request",
                    "replay id must contain only [A-Za-z0-9_-]",
                );
            }
            match hub.read_replay_text(id) {
                Ok(Some(text)) => HttpResponse::text(200, "OK", text),
                Ok(None) => HttpResponse::error(404, "Not Found", "replay not found"),
                Err(msg) => HttpResponse::error(400, "Bad Request", msg),
            }
        }
        ("POST", "/api/verify-replay") => {
            let verify_req: VerifyReplayRequest = match serde_json::from_slice(&req.body) {
                Ok(parsed) => parsed,
                Err(err) => {
                    return HttpResponse::error(
                        400,
                        "Bad Request",
                        format!("invalid VerifyReplayRequest JSON: {err}"),
                    );
                }
            };

            let ttrep_text = verify_req.ttrep_text.clone();
            let claimed = verify_req.claimed_checksum.clone();
            let verification = match tokio::task::spawn_blocking(move || {
                tank_ladder::verify_ttrep_replay(&ttrep_text, claimed.as_deref())
            })
            .await
            {
                Ok(result) => result,
                Err(err) => {
                    return HttpResponse::error(
                        500,
                        "Internal Server Error",
                        format!("replay verification worker failed: {err}"),
                    );
                }
            };

            match hub.record_verified_upload(&verify_req, verification) {
                Ok(resp) => HttpResponse::json(200, "OK", &resp),
                Err(err) => HttpResponse::error(500, "Internal Server Error", err),
            }
        }
        (_, "/api/health" | "/api/ladder" | "/api/replays" | "/api/verify-replay") => {
            HttpResponse::error(405, "Method Not Allowed", "method not allowed")
        }
        (_, p) if p.starts_with("/api/replays/") => {
            HttpResponse::error(405, "Method Not Allowed", "method not allowed")
        }
        _ => HttpResponse::error(404, "Not Found", "endpoint not found"),
    }
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == key {
            return Some(percent_decode_simple(v));
        }
    }
    None
}

fn percent_decode_simple(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn read_http_request(stream: &TcpStream) -> Result<HttpRequest, ReadRequestError> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];

    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(ReadRequestError::BadRequest("HTTP headers too large"));
        }
        let n = read_some(stream, &mut tmp)
            .await
            .map_err(ReadRequestError::Io)?;
        if n == 0 {
            return Err(ReadRequestError::BadRequest("unexpected EOF in HTTP headers"));
        }
        buf.extend_from_slice(&tmp[..n]);
    };

    let header_text = std::str::from_utf8(&buf[..header_end])
        .map_err(|_| ReadRequestError::BadRequest("non-UTF-8 HTTP headers"))?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines
        .next()
        .ok_or(ReadRequestError::BadRequest("missing HTTP request line"))?;

    let mut req_parts = request_line.split_whitespace();
    let method = req_parts
        .next()
        .ok_or(ReadRequestError::BadRequest("missing HTTP method"))?
        .to_ascii_uppercase();
    let target = req_parts
        .next()
        .ok_or(ReadRequestError::BadRequest("missing HTTP target"))?
        .to_string();
    let version = req_parts
        .next()
        .ok_or(ReadRequestError::BadRequest("missing HTTP version"))?;
    if !version.starts_with("HTTP/1.") {
        return Err(ReadRequestError::BadRequest("unsupported HTTP version"));
    }

    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(ReadRequestError::BadRequest("malformed HTTP header"));
        };
        let key = name.trim();
        let val = value.trim();
        if key.eq_ignore_ascii_case("content-length") {
            let parsed = val
                .parse::<usize>()
                .map_err(|_| ReadRequestError::BadRequest("invalid Content-Length header"))?;
            if parsed > MAX_BODY_BYTES {
                return Err(ReadRequestError::PayloadTooLarge);
            }
            content_length = Some(parsed);
        } else if key.eq_ignore_ascii_case("transfer-encoding")
            && val.to_ascii_lowercase().contains("chunked")
        {
            is_chunked = true;
        }
    }

    let body_start = header_end + 4;
    let mut body = buf.split_off(body_start);

    if is_chunked {
        body = read_chunked_body(stream, body).await?;
    } else if let Some(expected_len) = content_length {
        if body.len() > expected_len {
            body.truncate(expected_len);
        }
        while body.len() < expected_len {
            let remaining = expected_len - body.len();
            let to_read = remaining.min(tmp.len());
            let n = read_some(stream, &mut tmp[..to_read])
                .await
                .map_err(ReadRequestError::Io)?;
            if n == 0 {
                return Err(ReadRequestError::BadRequest("unexpected EOF in HTTP body"));
            }
            body.extend_from_slice(&tmp[..n]);
        }
    } else {
        body.clear();
    }

    Ok(HttpRequest {
        method,
        target,
        body,
    })
}

async fn read_chunked_body(
    stream: &TcpStream,
    mut raw: Vec<u8>,
) -> Result<Vec<u8>, ReadRequestError> {
    let mut decoded = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut cursor = 0usize;

    loop {
        // Read until next CRLF for chunk size line.
        let line_end = loop {
            if let Some(rel) = raw[cursor..].windows(2).position(|w| w == b"\r\n") {
                break cursor + rel;
            }
            if raw.len() - cursor > 1024 {
                return Err(ReadRequestError::BadRequest("chunk size line too long"));
            }
            let n = read_some(stream, &mut tmp)
                .await
                .map_err(ReadRequestError::Io)?;
            if n == 0 {
                return Err(ReadRequestError::BadRequest("unexpected EOF in chunked body"));
            }
            raw.extend_from_slice(&tmp[..n]);
        };

        let size_line = std::str::from_utf8(&raw[cursor..line_end])
            .map_err(|_| ReadRequestError::BadRequest("invalid chunk size UTF-8"))?;
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(size_hex, 16)
            .map_err(|_| ReadRequestError::BadRequest("invalid chunk size hex"))?;
        cursor = line_end + 2;

        if chunk_len == 0 {
            break;
        }
        if decoded.len().saturating_add(chunk_len) > MAX_BODY_BYTES {
            return Err(ReadRequestError::PayloadTooLarge);
        }

        let needed = cursor + chunk_len + 2;
        while raw.len() < needed {
            let n = read_some(stream, &mut tmp)
                .await
                .map_err(ReadRequestError::Io)?;
            if n == 0 {
                return Err(ReadRequestError::BadRequest("unexpected EOF in chunk data"));
            }
            raw.extend_from_slice(&tmp[..n]);
        }

        decoded.extend_from_slice(&raw[cursor..cursor + chunk_len]);
        if &raw[cursor + chunk_len..cursor + chunk_len + 2] != b"\r\n" {
            return Err(ReadRequestError::BadRequest("missing CRLF after chunk"));
        }
        cursor += chunk_len + 2;

        // Compact consumed prefix periodically.
        if cursor >= 8192 {
            raw.drain(..cursor);
            cursor = 0;
        }
    }

    Ok(decoded)
}

async fn read_some(stream: &TcpStream, buf: &mut [u8]) -> io::Result<usize> {
    loop {
        stream.readable().await?;
        match stream.try_read(buf) {
            Ok(n) => return Ok(n),
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
}

async fn write_all_stream(stream: &TcpStream, mut data: &[u8]) -> io::Result<()> {
    while !data.is_empty() {
        stream.writable().await?;
        match stream.try_write(data) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "failed to write whole HTTP response",
                ));
            }
            Ok(n) => data = &data[n..],
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
