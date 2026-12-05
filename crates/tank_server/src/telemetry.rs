//! Live room stats registry and JSONL match telemetry store (`logs/matches.jsonl`).

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write as IoWrite};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_RECENT_MATCHES: usize = 80;
const MAX_CLIENT_PAYLOAD_BYTES: usize = 8 * 1024;

#[derive(Clone, Debug)]
pub(crate) struct LiveSeatStats {
    pub slot: u8,
    pub name: String,
    pub role: &'static str,
    pub connected: bool,
    pub score: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct LiveRoomStats {
    pub room_id: String,
    pub in_match: bool,
    pub brawl_mode: bool,
    pub team_2v2: bool,
    pub tank_count: usize,
    pub human_clients: usize,
    pub round: u64,
    pub tick: u64,
    pub seats: Vec<LiveSeatStats>,
    pub updated_at_ms: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct RoundPlayerSummary {
    pub name: String,
    pub score: u64,
    pub is_bot: bool,
}

pub(crate) struct ServerRoundRecord {
    pub room_id: String,
    pub mode: String,
    pub brawl_mode: bool,
    pub team_2v2: bool,
    pub round: u64,
    pub duration_ticks: u64,
    pub tank_count: usize,
    pub winner: Option<String>,
    pub players: Vec<RoundPlayerSummary>,
}

pub(crate) struct TelemetryStore {
    started_at_ms: u64,
    log_path: PathBuf,
    live_rooms: Mutex<HashMap<String, LiveRoomStats>>,
    recent_matches: Mutex<VecDeque<String>>,
    file_lock: Mutex<()>,
    total_rounds_recorded: AtomicU64,
}

impl TelemetryStore {
    pub(crate) fn new(repo_root: &Path) -> Self {
        let log_path = repo_root.join("logs").join("matches.jsonl");
        let mut recent = VecDeque::with_capacity(MAX_RECENT_MATCHES);
        let mut loaded_count = 0u64;

        if let Ok(file) = fs::File::open(&log_path) {
            let reader = BufReader::new(file);
            for line in reader.lines().map_while(Result::ok) {
                let trimmed = line.trim();
                if trimmed.is_empty() || !is_valid_json_object(trimmed) {
                    continue;
                }
                loaded_count = loaded_count.saturating_add(1);
                if recent.len() >= MAX_RECENT_MATCHES {
                    recent.pop_front();
                }
                recent.push_back(trimmed.to_string());
            }
        }

        Self {
            started_at_ms: now_unix_ms(),
            log_path,
            live_rooms: Mutex::new(HashMap::new()),
            recent_matches: Mutex::new(recent),
            file_lock: Mutex::new(()),
            total_rounds_recorded: AtomicU64::new(loaded_count),
        }
    }

    pub(crate) fn update_room(&self, stats: LiveRoomStats) {
        let mut map = self.live_rooms.lock().unwrap_or_else(|e| e.into_inner());
        map.insert(stats.room_id.clone(), stats);
    }

    pub(crate) fn remove_room(&self, room_id: &str) {
        let mut map = self.live_rooms.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(room_id);
    }

    pub(crate) fn record_server_round(&self, rec: ServerRoundRecord) {
        let ts_ms = now_unix_ms();
        let mut line = String::with_capacity(256);
        let _ = write!(line, "{{\"ts_ms\":{ts_ms},\"source\":\"server\",\"room_id\":");
        push_json_escaped(&mut line, &rec.room_id);
        line.push_str(",\"mode\":");
        push_json_escaped(&mut line, &rec.mode);
        let _ = write!(
            line,
            ",\"brawl_mode\":{},\"team_2v2\":{},\"round\":{},\"duration_ticks\":{},\"tank_count\":{},\"winner\":",
            rec.brawl_mode,
            rec.team_2v2,
            rec.round,
            rec.duration_ticks,
            rec.tank_count,
        );
        match &rec.winner {
            Some(w) => push_json_escaped(&mut line, w),
            None => line.push_str("null"),
        }
        line.push_str(",\"players\":[");
        for (i, p) in rec.players.iter().enumerate() {
            if i > 0 {
                line.push(',');
            }
            line.push_str("{\"name\":");
            push_json_escaped(&mut line, &p.name);
            let _ = write!(line, ",\"score\":{},\"is_bot\":{}}}", p.score, p.is_bot);
        }
        line.push_str("]}");

        self.push_and_persist(line);
    }

    pub(crate) fn record_client_telemetry(&self, raw_body: &str) -> Result<(), &'static str> {
        let trimmed = raw_body.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_CLIENT_PAYLOAD_BYTES {
            return Err("payload empty or too large");
        }
        if !is_valid_json_object(trimmed) {
            return Err("payload must be a valid JSON object");
        }
        // Collapse any raw newlines outside strings into single spaces so JSONL stays 1-line.
        let compact = compact_single_line_json(trimmed);
        let ts_ms = now_unix_ms();
        let line = format!(
            "{{\"ts_ms\":{ts_ms},\"source\":\"client_local\",\"data\":{compact}}}"
        );
        self.push_and_persist(line);
        Ok(())
    }

    fn push_and_persist(&self, line: String) {
        self.total_rounds_recorded.fetch_add(1, Ordering::Relaxed);
        {
            let mut recent = self.recent_matches.lock().unwrap_or_else(|e| e.into_inner());
            if recent.len() >= MAX_RECENT_MATCHES {
                recent.pop_front();
            }
            recent.push_back(line.clone());
        }

        let _guard = self.file_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(parent) = self.log_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)
        {
            let _ = writeln!(file, "{line}");
        }
    }

    pub(crate) fn stats_json(&self, tick_hz: u32, active_ws_clients: usize) -> String {
        let now_ms = now_unix_ms();
        let uptime_secs = now_ms.saturating_sub(self.started_at_ms) / 1000;
        let total_recorded = self.total_rounds_recorded.load(Ordering::Relaxed);

        let rooms: Vec<LiveRoomStats> = {
            let map = self.live_rooms.lock().unwrap_or_else(|e| e.into_inner());
            let mut list: Vec<LiveRoomStats> = map.values().cloned().collect();
            list.sort_by(|a, b| a.room_id.cmp(&b.room_id));
            list
        };

        let recent: Vec<String> = {
            let q = self.recent_matches.lock().unwrap_or_else(|e| e.into_inner());
            q.iter().rev().take(30).cloned().collect()
        };

        let mut out = String::with_capacity(1024 + recent.len() * 128);
        let _ = write!(
            out,
            "{{\"ok\":true,\"uptime_secs\":{uptime_secs},\"tick_hz\":{tick_hz},\
             \"active_ws_clients\":{active_ws_clients},\"active_room_count\":{},\
             \"total_rounds_recorded\":{total_recorded},\"live_rooms\":[",
            rooms.len()
        );

        for (idx, r) in rooms.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            out.push_str("{\"room_id\":");
            push_json_escaped(&mut out, &r.room_id);
            let _ = write!(
                out,
                ",\"in_match\":{},\"brawl_mode\":{},\"team_2v2\":{},\"tank_count\":{},\
                 \"human_clients\":{},\"round\":{},\"tick\":{},\"updated_at_ms\":{},\"seats\":[",
                r.in_match,
                r.brawl_mode,
                r.team_2v2,
                r.tank_count,
                r.human_clients,
                r.round,
                r.tick,
                r.updated_at_ms,
            );
            for (si, s) in r.seats.iter().enumerate() {
                if si > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{{\"slot\":{},\"name\":", s.slot);
                push_json_escaped(&mut out, &s.name);
                out.push_str(",\"role\":");
                push_json_escaped(&mut out, s.role);
                let _ = write!(out, ",\"connected\":{},\"score\":{}}}", s.connected, s.score);
            }
            out.push_str("]}");
        }

        out.push_str("],\"recent_matches\":[");
        for (idx, item) in recent.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            out.push_str(item);
        }
        out.push_str("]}");
        out
    }
}

pub(crate) fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub(crate) fn push_json_escaped(out: &mut String, s: &str) {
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

fn compact_single_line_json(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_str = false;
    let mut escaped = false;
    for ch in input.chars() {
        if in_str {
            if escaped {
                escaped = false;
                out.push(ch);
            } else if ch == '\\' {
                escaped = true;
                out.push(ch);
            } else if ch == '"' {
                in_str = false;
                out.push(ch);
            } else {
                out.push(ch);
            }
        } else if ch == '"' {
            in_str = true;
            out.push(ch);
        } else if ch == '\n' || ch == '\r' || ch == '\t' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

/// Strict zero-dependency JSON object validator (prevents corrupting JSONL or `/api/stats`).
pub(crate) fn is_valid_json_object(input: &str) -> bool {
    let bytes = input.as_bytes();
    let mut pos = 0usize;
    skip_ws(bytes, &mut pos);
    if bytes.get(pos) != Some(&b'{') {
        return false;
    }
    if !parse_object(bytes, &mut pos, 0) {
        return false;
    }
    skip_ws(bytes, &mut pos);
    pos == bytes.len()
}

fn skip_ws(b: &[u8], pos: &mut usize) {
    while let Some(&c) = b.get(*pos) {
        if matches!(c, b' ' | b'\t' | b'\r' | b'\n') {
            *pos += 1;
        } else {
            break;
        }
    }
}

fn parse_value(b: &[u8], pos: &mut usize, depth: usize) -> bool {
    if depth > 16 {
        return false;
    }
    skip_ws(b, pos);
    let Some(&c) = b.get(*pos) else {
        return false;
    };
    match c {
        b'{' => parse_object(b, pos, depth + 1),
        b'[' => parse_array(b, pos, depth + 1),
        b'"' => parse_string(b, pos),
        b't' => parse_lit(b, pos, b"true"),
        b'f' => parse_lit(b, pos, b"false"),
        b'n' => parse_lit(b, pos, b"null"),
        b'-' | b'0'..=b'9' => parse_number(b, pos),
        _ => false,
    }
}

fn parse_object(b: &[u8], pos: &mut usize, depth: usize) -> bool {
    if b.get(*pos) != Some(&b'{') {
        return false;
    }
    *pos += 1;
    skip_ws(b, pos);
    if b.get(*pos) == Some(&b'}') {
        *pos += 1;
        return true;
    }
    loop {
        skip_ws(b, pos);
        if !parse_string(b, pos) {
            return false;
        }
        skip_ws(b, pos);
        if b.get(*pos) != Some(&b':') {
            return false;
        }
        *pos += 1;
        if !parse_value(b, pos, depth) {
            return false;
        }
        skip_ws(b, pos);
        match b.get(*pos) {
            Some(&b',') => {
                *pos += 1;
            }
            Some(&b'}') => {
                *pos += 1;
                return true;
            }
            _ => return false,
        }
    }
}

fn parse_array(b: &[u8], pos: &mut usize, depth: usize) -> bool {
    if b.get(*pos) != Some(&b'[') {
        return false;
    }
    *pos += 1;
    skip_ws(b, pos);
    if b.get(*pos) == Some(&b']') {
        *pos += 1;
        return true;
    }
    loop {
        if !parse_value(b, pos, depth) {
            return false;
        }
        skip_ws(b, pos);
        match b.get(*pos) {
            Some(&b',') => {
                *pos += 1;
            }
            Some(&b']') => {
                *pos += 1;
                return true;
            }
            _ => return false,
        }
    }
}

fn parse_string(b: &[u8], pos: &mut usize) -> bool {
    if b.get(*pos) != Some(&b'"') {
        return false;
    }
    *pos += 1;
    while let Some(&c) = b.get(*pos) {
        if c == b'"' {
            *pos += 1;
            return true;
        }
        if c == b'\\' {
            *pos += 1;
            let Some(&esc) = b.get(*pos) else {
                return false;
            };
            match esc {
                b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {
                    *pos += 1;
                }
                b'u' => {
                    *pos += 1;
                    for _ in 0..4 {
                        match b.get(*pos) {
                            Some(h) if h.is_ascii_hexdigit() => *pos += 1,
                            _ => return false,
                        }
                    }
                }
                _ => return false,
            }
        } else if c < 0x20 {
            return false;
        } else {
            *pos += 1;
        }
    }
    false
}

fn parse_lit(b: &[u8], pos: &mut usize, lit: &[u8]) -> bool {
    if b[*pos..].starts_with(lit) {
        *pos += lit.len();
        true
    } else {
        false
    }
}

fn parse_number(b: &[u8], pos: &mut usize) -> bool {
    if b.get(*pos) == Some(&b'-') {
        *pos += 1;
    }
    match b.get(*pos) {
        Some(b'0') => *pos += 1,
        Some(b'1'..=b'9') => {
            *pos += 1;
            while matches!(b.get(*pos), Some(b'0'..=b'9')) {
                *pos += 1;
            }
        }
        _ => return false,
    }
    if b.get(*pos) == Some(&b'.') {
        *pos += 1;
        if !matches!(b.get(*pos), Some(b'0'..=b'9')) {
            return false;
        }
        while matches!(b.get(*pos), Some(b'0'..=b'9')) {
            *pos += 1;
        }
    }
    if matches!(b.get(*pos), Some(b'e' | b'E')) {
        *pos += 1;
        if matches!(b.get(*pos), Some(b'+' | b'-')) {
            *pos += 1;
        }
        if !matches!(b.get(*pos), Some(b'0'..=b'9')) {
            return false;
        }
        while matches!(b.get(*pos), Some(b'0'..=b'9')) {
            *pos += 1;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_validator_accepts_valid_and_rejects_malformed() {
        assert!(is_valid_json_object(
            r#"{"mode":"1v1","round":3,"scores":[2,1],"winner":"P1","brawl":true}"#
        ));
        assert!(!is_valid_json_object("[1,2,3]"));
        assert!(!is_valid_json_object(r#"{"unterminated": "abc"#));
        assert!(!is_valid_json_object(r#"{"bad": tru}"#));
        assert!(!is_valid_json_object(""));
    }
}
