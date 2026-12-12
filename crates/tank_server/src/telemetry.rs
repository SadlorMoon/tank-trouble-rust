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
const MAX_AUTO_REPLAY_FILES: usize = 100;
pub(crate) const MAX_REPLAY_BYTES: usize = 4 * 1024 * 1024;

static REPLAY_FILE_SEQ: AtomicU64 = AtomicU64::new(1);
static REPLAY_SAVE_LOCK: Mutex<()> = Mutex::new(());

fn fnv1a64_hex12(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{:012x}", hash & 0xffff_ffff_ffff)
}

#[derive(Clone, Debug)]
pub(crate) struct RoundKillSummary {
    pub tick: u64,
    pub killer: String,
    pub victim: String,
    pub weapon: &'static str,
}

pub(crate) fn save_recorded_replay(
    repo_root: &Path,
    tag: &str,
    bytes: &[u8],
) -> Result<String, String> {
    if bytes.is_empty() || bytes.len() > MAX_REPLAY_BYTES {
        return Err("replay size out of bounds".to_string());
    }
    tank_core::TtrepReplay::decode(bytes).map_err(|e| format!("invalid ttrep payload: {e}"))?;

    let digest12 = fnv1a64_hex12(bytes);
    let suffix = format!("_{digest12}.ttrep");
    let _guard = REPLAY_SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let replays_dir = repo_root.join("replays");
    fs::create_dir_all(&replays_dir).map_err(|e| format!("create replays dir failed: {e}"))?;

    if let Ok(entries) = fs::read_dir(&replays_dir) {
        let mut existing: Vec<(String, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let path = e.path();
                if name.to_ascii_lowercase().ends_with(".ttrep") && e.file_type().is_ok_and(|t| t.is_file()) {
                    Some((name, path))
                } else {
                    None
                }
            })
            .collect();
        existing.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, path) in existing {
            if name.to_ascii_lowercase().ends_with(&suffix) {
                if fs::read(&path).map_or(false, |old| old == bytes) {
                    return Ok(name);
                }
            } else if fs::metadata(&path).map_or(false, |m| m.len() == bytes.len() as u64)
                && fs::read(&path).map_or(false, |old| old == bytes)
            {
                return Ok(name);
            }
        }
    }

    let safe_tag: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    let safe_tag = safe_tag.trim_matches('_');
    let safe_tag = if safe_tag.is_empty() {
        "round"
    } else {
        safe_tag
    };

    let ts_ms = now_unix_ms();
    let seq = REPLAY_FILE_SEQ.fetch_add(1, Ordering::Relaxed) % 1000;
    let filename = format!("{ts_ms:013}_{seq:03}_{safe_tag}_{digest12}.ttrep");
    let target = replays_dir.join(&filename);
    // Old files (including manually copied and pre-upgrade recordings) have no ownership
    // record. Keep flat URLs, but never infer ownership from a sortable filename.
    let registry = replays_dir.join(".recorded");
    fs::create_dir_all(&registry).map_err(|e| format!("create replay index: {e}"))?;
    if !fs::symlink_metadata(&registry).is_ok_and(|m| m.is_dir()) {
        return Err("invalid replay index directory".into());
    }
    let mut file = OpenOptions::new().create_new(true).write(true).open(&target)
        .map_err(|e| format!("create replay: {e}"))?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&target);
        return Err(format!("write replay: {e}"));
    }
    drop(file);
    // A missing marker leaks storage rather than authorizing deletion. Track the content
    // digest too: a manually replaced file with the same name is no longer ours.
    let marker = registry.join(&filename);
    OpenOptions::new().create_new(true).write(true).open(&marker)
        .and_then(|mut f| f.write_all(digest12.as_bytes()))
        .map_err(|e| format!("register replay: {e}"))?;
    if let Ok(entries) = fs::read_dir(&registry) {
        let mut older = Vec::new();
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_file()) { continue; }
            let Ok(name) = entry.file_name().into_string() else { continue };
            if name == filename || !name.ends_with(".ttrep") { continue; }
            let path = replays_dir.join(&name);
            let Ok(meta) = path.symlink_metadata() else {
                if !path.exists() { let _ = fs::remove_file(entry.path()); }
                continue;
            };
            if meta.is_file() && meta.len() <= MAX_REPLAY_BYTES as u64 {
                older.push((meta.modified().unwrap_or(UNIX_EPOCH),path,entry.path()));
            }
        }
        older.sort_unstable();
        let mut excess = (older.len()+1).saturating_sub(MAX_AUTO_REPLAY_FILES);
        for (_, path, marker) in older {
            if excess == 0 { break; }
            let Ok(stored) = fs::read_to_string(&marker) else { continue; };
            let Ok(old) = fs::read(&path) else { continue; };
            if stored != fnv1a64_hex12(&old) || fs::remove_file(&path).is_ok() {
                let _ = fs::remove_file(marker);
                excess -= 1;
            }
        }
    }
    if !fs::read(&target).is_ok_and(|saved| saved == bytes) {
        return Err("saved replay is missing or incomplete".into());
    }
    Ok(filename)
}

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
    pub role: &'static str,
    pub team: Option<u8>,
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
    pub replay_file: Option<String>,
    pub kills: Vec<RoundKillSummary>,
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
            let _ = write!(line, ",\"score\":{},\"is_bot\":{},\"role\":\"{}\",\"team\":{}}}",
                p.score, p.is_bot, p.role, p.team.map_or_else(|| "null".into(), |t| t.to_string()));
        }
        line.push(']');
        if let Some(rf) = &rec.replay_file {
            line.push_str(",\"replay_file\":");
            push_json_escaped(&mut line, rf);
        }
        if !rec.kills.is_empty() {
            line.push_str(",\"kills\":[");
            for (i, k) in rec.kills.iter().enumerate() {
                if i > 0 {
                    line.push(',');
                }
                let _ = write!(line, "{{\"tick\":{},\"killer\":", k.tick);
                push_json_escaped(&mut line, &k.killer);
                line.push_str(",\"victim\":");
                push_json_escaped(&mut line, &k.victim);
                line.push_str(",\"weapon\":");
                push_json_escaped(&mut line, k.weapon);
                line.push('}');
            }
            line.push(']');
        }
        line.push('}');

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
        const LOG_CAP:u64=8 * 1024 * 1024;
        if self.log_path.metadata().map_or(0, |m|m.len()).saturating_add(line.len() as u64 + 1)>LOG_CAP {
            let old=self.log_path.with_extension("jsonl.previous");
            if old.exists() && fs::remove_file(&old).is_err() { return; }
            if fs::rename(&self.log_path,old).is_err() { return; }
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
    serde_json::from_str::<serde_json::Value>(input)
        .and_then(|v| serde_json::to_string(&v))
        .unwrap_or_else(|_| input.replace(['\r', '\n', '\t'], " "))
}

/// Strict JSON object validator (prevents corrupting JSONL or `/api/stats`).
pub(crate) fn is_valid_json_object(input: &str) -> bool {
    matches!(
        serde_json::from_str::<serde_json::Value>(input),
        Ok(serde_json::Value::Object(_))
    )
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
