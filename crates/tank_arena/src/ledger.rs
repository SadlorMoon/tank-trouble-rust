//! Training ledger of a black-box package (T23).
//!
//! A package that carries `budget.json` next to its `bin/` folder is a training
//! package. There the arena itself writes every game it plays into
//! `ledger/games.jsonl`, whoever started it, so a budget cannot be dodged by
//! calling the arena directly. In the saver tier the arena also refuses games
//! once the time (or game) budget is spent and enforces `max_parallel` slots,
//! queueing the rest. The clock starts at the first use of the arena: a game,
//! a progress report or a budget query.
//!
//! `tank_arena progress` lets the bot-writing AI report its own estimate, and
//! every game or report rewrites `进度记录.md`. The person watching reads all
//! training folders at once on the page `tank_arena overview` writes
//! (`overview.rs`); it states only what the ledgers hold.

use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const BUDGET_FILE: &str = "budget.json";
pub const LEDGER_DIR: &str = "ledger";
pub const GAMES_FILE: &str = "games.jsonl";
pub const PROGRESS_FILE: &str = "progress.jsonl";
/// Written by the training tool after each evaluation job.
pub const EVALS_FILE: &str = "evals.jsonl";
/// When the clock started: written once, at the first use of the arena.
pub const CLOCK_FILE: &str = "clock.json";
const LOCK_FILE: &str = "arena.lock";
/// The reports, games and evaluations as a plain diary, for the hand-in.
pub const DIARY_FILE: &str = "进度记录.md";
const MAX_NOTE_CHARS: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// A time limit (or a fixed number of games), up to `max_parallel` concurrent games, no sub-agents.
    Saver,
    /// No limits; the ledger only records.
    Free,
}

impl Tier {
    pub fn label(self) -> &'static str {
        match self {
            Tier::Saver => "省钱档",
            Tier::Free => "自由档",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    pub tier: Tier,
    /// Games (rounds) allowed in the saver tier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_games: Option<u64>,
    /// Minutes allowed in the saver tier, from the first use of the arena.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_minutes: Option<u64>,
    /// Maximum concurrent games allowed in the saver tier (default 1 when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_parallel: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub tier: Tier,
    pub max_games: Option<u64>,
    pub used_games: u64,
    pub remaining_games: Option<u64>,
    pub games_started: u64,
    pub games_unfinished: u64,
    /// The saver tier's time limit.
    pub max_minutes: Option<u64>,
    /// The saver tier's concurrency limit (1 when omitted in budget.json).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_parallel: Option<u64>,
    /// When the clock started; `None` before the first use of the arena.
    pub started_ms: Option<u64>,
    pub used_ms: u64,
    /// Zero when final submission is open. The 30-minute saver tier reserves 28 minutes for iteration.
    pub submission_wait_ms: u64,
    /// Time left under the limit; 0 once it is up.
    pub remaining_ms: Option<u64>,
}

/// What the arena knows about a game before it starts.
#[derive(Clone, Debug, Default, Serialize)]
pub struct GameStart {
    pub rounds: u64,
    pub seed: u64,
    pub mode: String,
    pub bots: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teams: Option<Vec<u8>>,
    pub team_chat: bool,
    pub timeout_ms: u64,
}

/// What the arena knows after it.
#[derive(Clone, Debug, Default, Serialize)]
pub struct GameEnd {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub rounds_played: u64,
    pub scores: Vec<u64>,
    pub ticks: u64,
    pub seats: Vec<SeatEnd>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SeatEnd {
    pub name: String,
    pub timeouts: u64,
    pub invalid_replies: u64,
    pub crashed: bool,
    pub max_latency_ms: f64,
    pub max_processed_latency_ms: f64,
}

pub struct Ledger {
    root: PathBuf,
    budget: Budget,
}

/// One game in progress. Holds the saver tier's lock until finished or dropped.
pub struct GameTicket {
    id: String,
    started_ms: u64,
    _lock: Option<File>,
}

impl GameTicket {
    /// The game's id in `games.jsonl`.
    pub fn id(&self) -> &str {
        &self.id
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn read_lines(path: &Path) -> Vec<serde_json::Value> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str(&line).ok())
        .collect()
}

fn append_line(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create `{}`: {e}", dir.display()))?;
    }
    let mut line = serde_json::to_string(value).map_err(|e| e.to_string())?;
    line.push('\n');
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("cannot open `{}`: {e}", path.display()))?;
    // One write per line, so lines from games running side by side never interleave.
    file.write_all(line.as_bytes())
        .and_then(|_| file.flush())
        .map_err(|e| format!("cannot write `{}`: {e}", path.display()))
}

impl Ledger {
    /// The package root is the folder above the arena's `bin/` folder.
    pub fn package_root() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let exe = exe.canonicalize().unwrap_or(exe);
        Some(exe.parent()?.parent()?.to_path_buf())
    }

    /// The ledger of the package this arena belongs to, if it is a training package.
    pub fn find() -> Result<Option<Self>, String> {
        match Self::package_root() {
            Some(root) => Self::open(&root),
            None => Ok(None),
        }
    }

    /// `Ok(None)` when `root` has no `budget.json` (not a training package).
    /// Where a game's bot stderr goes when the command did not say: `ledger/bot_stderr/<id>/`.
    pub fn stderr_dir(&self, ticket: &GameTicket) -> PathBuf {
        self.root.join(LEDGER_DIR).join("bot_stderr").join(&ticket.id)
    }

    pub fn open(root: &Path) -> Result<Option<Self>, String> {
        let path = root.join(BUDGET_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("cannot read `{}`: {e}", path.display())),
        };
        let budget: Budget = serde_json::from_str(&text)
            .map_err(|e| format!("`{}` is not a valid budget file: {e}", path.display()))?;
        if budget.tier == Tier::Saver
            && budget.max_games.is_none_or(|n| n == 0)
            && budget.max_minutes.is_none_or(|n| n == 0)
        {
            return Err(format!(
                "`{}`: the saver tier needs max_minutes ≥ 1 or max_games ≥ 1",
                path.display()
            ));
        }
        Ok(Some(Self { root: root.to_path_buf(), budget }))
    }

    /// The package folder this ledger belongs to.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn budget(&self) -> &Budget {
        &self.budget
    }

    /// Unix timestamp (ms) when the saver tier's time budget expires, if active.
    pub fn deadline_ms(&self) -> Option<u64> {
        if self.budget.tier != Tier::Saver {
            return None;
        }
        let max_min = self.budget.max_minutes?;
        let started = self.clock_ms()?;
        Some(started.saturating_add(max_min.saturating_mul(60_000)))
    }

    fn dir(&self) -> PathBuf {
        self.root.join(LEDGER_DIR)
    }

    pub fn diary_path(&self) -> PathBuf {
        self.root.join(DIARY_FILE)
    }

    pub fn games(&self) -> Vec<serde_json::Value> {
        read_lines(&self.dir().join(GAMES_FILE))
    }

    pub fn reports(&self) -> Vec<serde_json::Value> {
        read_lines(&self.dir().join(PROGRESS_FILE))
    }

    pub fn evals(&self) -> Vec<serde_json::Value> {
        read_lines(&self.dir().join(EVALS_FILE))
    }

    fn clock_ms(&self) -> Option<u64> {
        let text = fs::read_to_string(self.dir().join(CLOCK_FILE)).ok()?;
        serde_json::from_str::<serde_json::Value>(&text).ok()?["started_unix_ms"].as_u64()
    }

    /// When the clock started: the clock file, or the earliest record if that is older
    /// (a deleted clock file does not restart the clock).
    pub fn started_ms(&self) -> Option<u64> {
        let first = |v: Vec<serde_json::Value>| v.iter().filter_map(|x| x["unix_ms"].as_u64()).min();
        [self.clock_ms(), first(self.games()), first(self.reports()), first(self.evals())]
            .into_iter()
            .flatten()
            .min()
    }

    /// The latest thing written to the ledger.
    pub fn last_activity_ms(&self) -> Option<u64> {
        let last = |v: Vec<serde_json::Value>| v.iter().filter_map(|x| x["unix_ms"].as_u64()).max();
        [self.clock_ms(), last(self.games()), last(self.reports()), last(self.evals())]
            .into_iter()
            .flatten()
            .max()
    }

    /// Starts the clock if it has not started yet. Called by every use of the arena
    /// that touches the ledger; reading the ledger from outside never starts it.
    pub fn start_clock(&self) -> Result<(), String> {
        if self.clock_ms().is_some() {
            return Ok(());
        }
        let dir = self.dir();
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create `{}`: {e}", dir.display()))?;
        let path = dir.join(CLOCK_FILE);
        let started = self.started_ms().unwrap_or_else(now_ms);
        let text = format!("{{\"started_unix_ms\":{started}}}\n");
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => file
                .write_all(text.as_bytes())
                .map_err(|e| format!("cannot write `{}`: {e}", path.display())),
            // Another arena started it a moment ago.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(format!("cannot create `{}`: {e}", path.display())),
        }
    }

    pub fn status(&self) -> Status {
        self.status_at(now_ms())
    }

    pub fn status_at(&self, now: u64) -> Status {
        let lines = self.games();
        let starts: Vec<&serde_json::Value> =
            lines.iter().filter(|v| v["event"] == "start").collect();
        let used: u64 = starts.iter().map(|v| v["rounds"].as_u64().unwrap_or(1)).sum();
        let ended = lines.iter().filter(|v| v["event"] == "end").count() as u64;
        let (max, minutes, parallel) = match self.budget.tier {
            Tier::Saver => (
                self.budget.max_games,
                self.budget.max_minutes,
                Some(self.budget.max_parallel.unwrap_or(1).max(1)),
            ),
            Tier::Free => (None, None, None),
        };
        let started_ms = self.started_ms();
        let used_ms = started_ms.map_or(0, |s| now.saturating_sub(s));
        Status {
            tier: self.budget.tier,
            max_games: max,
            used_games: used,
            remaining_games: max.map(|m| m.saturating_sub(used)),
            games_started: starts.len() as u64,
            games_unfinished: (starts.len() as u64).saturating_sub(ended),
            max_minutes: minutes,
            max_parallel: parallel,
            started_ms,
            used_ms,
            submission_wait_ms: if minutes == Some(30) { (28 * 60_000_u64).saturating_sub(used_ms) } else { 0 },
            remaining_ms: minutes.map(|m| (m * 60_000).saturating_sub(used_ms)),
        }
    }

    fn lock(&self, wait: bool) -> Result<Option<File>, String> {
        if self.budget.tier != Tier::Saver {
            return Ok(None);
        }
        let dir = self.dir();
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create `{}`: {e}", dir.display()))?;
        let slots = self.budget.max_parallel.unwrap_or(1).max(1);
        if slots == 1 {
            let path = dir.join(LOCK_FILE);
            let file = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
                .map_err(|e| format!("cannot open `{}`: {e}", path.display()))?;
            match file.try_lock() {
                Ok(()) => return Ok(Some(file)),
                Err(fs::TryLockError::WouldBlock) if wait => {}
                Err(fs::TryLockError::WouldBlock) => return Err("another game is running".into()),
                Err(fs::TryLockError::Error(e)) => {
                    return Err(format!("cannot lock `{}`: {e}", path.display()))
                }
            }
            eprintln!("省钱档一次只跑一局：等上一局结束… (saver tier: waiting for the running game to finish)");
            file.lock().map_err(|e| format!("cannot lock `{}`: {e}", path.display()))?;
            return Ok(Some(file));
        }

        let mut warned = false;
        loop {
            for slot in 0..slots {
                let path = dir.join(format!("arena-slot-{slot}.lock"));
                let file = OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(&path)
                    .map_err(|e| format!("cannot open `{}`: {e}", path.display()))?;
                match file.try_lock() {
                    Ok(()) => return Ok(Some(file)),
                    Err(fs::TryLockError::WouldBlock) => continue,
                    Err(fs::TryLockError::Error(e)) => {
                        return Err(format!("cannot lock `{}`: {e}", path.display()))
                    }
                }
            }
            if !wait {
                return Err(format!("all {slots} parallel game slots are busy"));
            }
            if !warned {
                eprintln!(
                    "省钱档最多同时跑 {slots} 局：等空闲槽位… (saver tier: waiting for one of {slots} parallel slots)"
                );
                warned = true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    /// Charges a game before anything starts, so a killed run still counts.
    /// In the saver tier this waits for any running game, then refuses a game
    /// once the time is up or when it would go over the game budget. A game that
    /// started in time plays to its end.
    pub fn begin_game(&self, start: &GameStart) -> Result<GameTicket, String> {
        self.begin(start, true)
    }

    fn begin(&self, start: &GameStart, wait: bool) -> Result<GameTicket, String> {
        let lock = self.lock(wait)?;
        self.start_clock()?;
        let status = self.status();
        if let (Some(max), Some(0)) = (status.max_minutes, status.remaining_ms) {
            return Err(format!(
                "省钱档限时 {max} 分钟，从第一次用竞技场算起已过 {}，不能再开新局。\
                 请从已经冻结的版本里选一版交卷。\
                 (saver tier: the {max}-minute limit is up; no new games)",
                span_text(status.used_ms)
            ));
        }
        if let (Some(max), Some(left)) = (status.max_games, status.remaining_games) {
            if start.rounds > left {
                return Err(format!(
                    "省钱档总共 {max} 局，已用 {} 局，还剩 {left} 局，这次要 {} 局，不能再开。\
                     (saver tier budget: {max} games, {} used, {left} left, {} requested)",
                    status.used_games, start.rounds, status.used_games, start.rounds
                ));
            }
        }
        let started_ms = now_ms();
        let id = format!("{started_ms}-{}", std::process::id());
        let mut value = serde_json::to_value(start).map_err(|e| e.to_string())?;
        let obj = value.as_object_mut().expect("GameStart is an object");
        obj.insert("event".into(), "start".into());
        obj.insert("id".into(), id.clone().into());
        obj.insert("unix_ms".into(), started_ms.into());
        obj.insert("tier".into(), serde_json::to_value(self.budget.tier).unwrap_or_default());
        append_line(&self.dir().join(GAMES_FILE), &value)?;
        Ok(GameTicket { id, started_ms, _lock: lock })
    }

    /// Records how the game ended and refreshes the diary.
    pub fn finish_game(&self, ticket: GameTicket, end: &GameEnd) -> Result<(), String> {
        let ended_ms = now_ms();
        let mut value = serde_json::to_value(end).map_err(|e| e.to_string())?;
        let obj = value.as_object_mut().expect("GameEnd is an object");
        obj.insert("event".into(), "end".into());
        obj.insert("id".into(), ticket.id.clone().into());
        obj.insert("unix_ms".into(), ended_ms.into());
        obj.insert("wall_ms".into(), ended_ms.saturating_sub(ticket.started_ms).into());
        append_line(&self.dir().join(GAMES_FILE), &value)?;
        drop(ticket);
        self.write_diary()
    }

    /// The AI's own estimate: 0–100 and one short line.
    pub fn record_progress(&self, percent: u8, note: &str) -> Result<(), String> {
        if percent > 100 {
            return Err("progress must be 0–100".into());
        }
        let note: String = note
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MAX_NOTE_CHARS)
            .collect();
        self.start_clock()?;
        if percent == 100 {
            let wait = self.status().submission_wait_ms;
            if wait > 0 {
                return Err(format!("省钱档满 28 分钟才能交卷，还需 {} 秒。请继续复盘、改进和实测。", wait.div_ceil(1000)));
            }
        }
        let value = serde_json::json!({
            "unix_ms": now_ms(),
            "percent": percent,
            "note": note.trim(),
        });
        append_line(&self.dir().join(PROGRESS_FILE), &value)?;
        self.write_diary()
    }

    /// Rewrites `进度记录.md` in the package root.
    pub fn write_diary(&self) -> Result<(), String> {
        write_atomic(&self.diary_path(), &render_diary(self, now_ms()))
    }
}

pub(crate) fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("page");
    let tmp = path.with_file_name(format!(".{name}.writing"));
    fs::write(&tmp, text)
        .and_then(|_| fs::rename(&tmp, path))
        .map_err(|e| format!("cannot write `{}`: {e}", path.display()))
}

/// "2026-12-15 08:01 UTC" from Unix milliseconds.
pub fn utc_text(ms: u64) -> String {
    let secs = ms / 1000;
    let days = (secs / 86_400) as i64;
    let (h, m) = ((secs / 3600) % 24, (secs / 60) % 60);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02} {h:02}:{m:02} UTC")
}

fn one_line(s: &str) -> String {
    s.replace(['|', '\n', '\r'], " ")
}

fn render_diary(ledger: &Ledger, now: u64) -> String {
    let reports = ledger.reports();
    let evals = ledger.evals();
    let status = ledger.status_at(now);
    let start = status.started_ms.unwrap_or(now);
    let mut d = String::from(
        "# 进度记录\n\n由竞技场自动生成。时间按“开始后”算，开始 = 第一次用竞技场（开局、报进度或查 budget）。\n\n",
    );
    d.push_str(&format!(
        "- 档位：{}\n- 开始：{}\n- 到这份记录更新时：{}\n",
        status.tier.label(),
        utc_text(start),
        span_text(status.used_ms)
    ));
    if let (Some(max), Some(left)) = (status.max_minutes, status.remaining_ms) {
        d.push_str(&format!("- 限时：{max} 分钟，还剩 {}\n", span_text(left)));
    }
    match status.max_games {
        Some(max) => d.push_str(&format!("- 局数：已用 {} / {max} 局\n", status.used_games)),
        None => d.push_str(&format!("- 局数：已跑 {} 局\n", status.used_games)),
    }
    let full = evals.iter().filter(|v| v["kind"] == "full").count();
    d.push_str(&format!("- 完整评测：{full} 次\n\n## AI 报的进度\n\n"));
    if reports.is_empty() {
        d.push_str("（还没有报过）\n");
    } else {
        d.push_str("| 开始后 | 进度 | 说明 |\n|---|---|---|\n");
        for r in &reports {
            let at = r["unix_ms"].as_u64().unwrap_or(start);
            d.push_str(&format!(
                "| {} | {}% | {} |\n",
                span_text(at.saturating_sub(start)),
                r["percent"].as_u64().unwrap_or(0),
                one_line(r["note"].as_str().unwrap_or(""))
            ));
        }
    }
    if !evals.is_empty() {
        d.push_str("\n## 训练工具跑完的任务\n");
        for e in &evals {
            let at = e["unix_ms"].as_u64().unwrap_or(start);
            d.push_str(&format!(
                "\n### {} {}（开始后 {}）\n\n~~~\n{}\n~~~\n",
                one_line(e["job"].as_str().unwrap_or("")),
                one_line(e["version"].as_str().unwrap_or("")),
                span_text(at.saturating_sub(start)),
                e["table"].as_str().unwrap_or("").replace("~~~", "---")
            ));
        }
    }
    d
}

pub(crate) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// "12 分 05 秒" / "1 小时 03 分".
pub fn span_text(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h} 小时 {m:02} 分")
    } else {
        format!("{m} 分 {sec:02} 秒")
    }
}

/// Minutes still to go if the work keeps the pace of the latest report
/// (from 5 % on, and from a report at least a minute after the start).
pub fn eta_ms(start_ms: u64, report_ms: u64, percent: u8, now: u64) -> Option<i64> {
    if !(5..100).contains(&percent) || report_ms < start_ms + 60_000 {
        return None;
    }
    let spent = (report_ms - start_ms) as f64;
    let total = spent * 100.0 / f64::from(percent);
    Some((total - now.saturating_sub(start_ms) as f64).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tank_ledger_{name}_{}_{}", std::process::id(), now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn start(rounds: u64) -> GameStart {
        GameStart { rounds, seed: 1, mode: "classic".into(), bots: vec!["laika".into(); 2], ..Default::default() }
    }

    #[test]
    fn a_folder_without_a_budget_file_is_not_a_training_package() {
        let root = temp_root("none");
        assert!(Ledger::open(&root).unwrap().is_none());
        fs::write(root.join(BUDGET_FILE), r#"{"tier":"saver"}"#).unwrap();
        assert!(Ledger::open(&root).is_err(), "saver needs a time or game limit");
        fs::write(root.join(BUDGET_FILE), r#"{"tier":"saver","max_minutes":0}"#).unwrap();
        assert!(Ledger::open(&root).is_err());
        fs::write(root.join(BUDGET_FILE), r#"{"tier":"saver","max_minutes":30}"#).unwrap();
        assert!(Ledger::open(&root).unwrap().is_some());
        fs::write(root.join(BUDGET_FILE), r#"{"tier":"cheap","max_games":4}"#).unwrap();
        assert!(Ledger::open(&root).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_diary_lists_each_report_and_dates_read_as_utc() {
        assert_eq!(utc_text(0), "1970-01-01 00:00 UTC");
        assert_eq!(utc_text(1_797_323_029_694), "2026-12-15 08:23 UTC");
        let root = temp_root("diary");
        fs::write(root.join(BUDGET_FILE), r#"{"tier":"free"}"#).unwrap();
        let ledger = Ledger::open(&root).unwrap().unwrap();
        ledger.record_progress(0, "plan | three steps").unwrap();
        ledger.record_progress(40, "tuning brawl").unwrap();
        let diary = fs::read_to_string(root.join(DIARY_FILE)).unwrap();
        assert!(diary.contains("| 0% | plan   three steps |"), "{diary}");
        assert!(diary.contains("| 40% | tuning brawl |"), "{diary}");
        assert!(diary.contains("自由档"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_saver_tier_charges_before_playing_and_refuses_past_the_budget() {
        let root = temp_root("saver");
        fs::write(root.join(BUDGET_FILE), r#"{"tier":"saver","max_games":5}"#).unwrap();
        let ledger = Ledger::open(&root).unwrap().unwrap();
        let t = ledger.begin_game(&start(3)).unwrap();
        // Charged even before the game ends: a killed run still counts.
        assert_eq!(ledger.status().used_games, 3);
        assert_eq!(ledger.status().games_unfinished, 1);
        ledger.finish_game(t, &GameEnd { ok: true, rounds_played: 3, ..Default::default() }).unwrap();
        let err = ledger.begin_game(&start(3)).err().unwrap();
        assert!(err.contains("还剩 2 局"), "{err}");
        let t = ledger.begin_game(&start(2)).unwrap();
        ledger.finish_game(t, &GameEnd::default()).unwrap();
        let s = ledger.status();
        assert_eq!((s.used_games, s.remaining_games, s.games_unfinished), (5, Some(0), 0));
        assert_eq!((s.max_minutes, s.remaining_ms), (None, None), "no time limit unless asked");
        assert!(ledger.begin_game(&start(1)).is_err());
        assert!(ledger.diary_path().exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_saver_clock_starts_at_first_use_and_stops_new_games_when_time_is_up() {
        let root = temp_root("clock");
        fs::write(root.join(BUDGET_FILE), r#"{"tier":"saver","max_minutes":30}"#).unwrap();
        let ledger = Ledger::open(&root).unwrap().unwrap();
        // Reading does not start the clock; the first use does.
        let s = ledger.status();
        assert_eq!((s.started_ms, s.used_ms, s.remaining_ms), (None, 0, Some(30 * 60_000)));
        ledger.start_clock().unwrap();
        let started = ledger.status().started_ms.unwrap();
        ledger.start_clock().unwrap();
        assert_eq!(ledger.status().started_ms, Some(started), "it starts once");
        let s = ledger.status_at(started + 12 * 60_000);
        assert_eq!((s.used_ms, s.remaining_ms), (12 * 60_000, Some(18 * 60_000)));
        assert_eq!(ledger.status_at(started + 1_679_999).submission_wait_ms, 1);
        assert_eq!(ledger.status_at(started + 1_680_000).submission_wait_ms, 0);
        ledger.record_progress(99, "iterating").unwrap();
        assert!(ledger.record_progress(100, "done").unwrap_err().contains("28"));
        // Games are not limited, only recorded.
        let t = ledger.begin_game(&start(500)).unwrap();
        ledger.finish_game(t, &GameEnd::default()).unwrap();
        assert_eq!((ledger.status().used_games, ledger.status().remaining_games), (500, None));

        // 31 minutes ago: a game that had started plays on, no new one starts.
        let old = started - 31 * 60_000;
        fs::write(root.join(LEDGER_DIR).join(CLOCK_FILE), format!("{{\"started_unix_ms\":{old}}}")).unwrap();
        assert_eq!(ledger.status().remaining_ms, Some(0));
        let err = ledger.begin_game(&start(1)).err().unwrap();
        assert!(err.contains("省钱档限时 30 分钟") && err.contains("交卷"), "{err}");
        assert!(err.contains("limit is up"), "{err}");
        // Deleting the clock file does not give the time back: the records are older.
        let reports_file = root.join(LEDGER_DIR).join(PROGRESS_FILE);
        fs::write(&reports_file, format!("{{\"unix_ms\":{old},\"percent\":0,\"note\":\"go\"}}\n")).unwrap();
        fs::remove_file(root.join(LEDGER_DIR).join(CLOCK_FILE)).unwrap();
        assert!(ledger.begin_game(&start(1)).is_err());
        let diary = fs::read_to_string(ledger.diary_path()).unwrap();
        assert!(diary.contains("- 限时：30 分钟"), "{diary}");

        // The free tier has no limit.
        fs::write(root.join(BUDGET_FILE), r#"{"tier":"free"}"#).unwrap();
        let free = Ledger::open(&root).unwrap().unwrap();
        assert_eq!(free.status().remaining_ms, None);
        drop(free.begin_game(&start(1)).unwrap());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_saver_tier_runs_one_game_at_a_time_and_the_free_tier_does_not() {
        let root = temp_root("lock");
        fs::write(root.join(BUDGET_FILE), r#"{"tier":"saver","max_games":10}"#).unwrap();
        let ledger = Ledger::open(&root).unwrap().unwrap();
        let held = ledger.begin_game(&start(1)).unwrap();
        assert!(ledger.begin(&start(1), false).is_err(), "a second game must wait");
        drop(held);
        let again = ledger.begin(&start(1), false).unwrap();
        drop(again);

        fs::write(root.join(BUDGET_FILE), r#"{"tier":"free"}"#).unwrap();
        let free = Ledger::open(&root).unwrap().unwrap();
        let a = free.begin(&start(50), false).unwrap();
        let b = free.begin(&start(50), false).unwrap();
        let s = free.status();
        assert_eq!((s.max_games, s.remaining_games), (None, None));
        assert_eq!(s.used_games, 102, "the free tier still records every game");
        drop((a, b));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn progress_reports_land_in_the_diary_on_one_line() {
        let root = temp_root("page");
        fs::write(root.join(BUDGET_FILE), r#"{"tier":"saver","max_minutes":30}"#).unwrap();
        let ledger = Ledger::open(&root).unwrap().unwrap();
        assert!(ledger.record_progress(101, "x").is_err());
        assert!(ledger.status().started_ms.is_none(), "a refused report starts nothing");
        ledger.record_progress(0, "先读文档，分四步").unwrap();
        ledger.record_progress(40, "在调乱斗躲子弹\n第二行").unwrap();
        let diary = fs::read_to_string(ledger.diary_path()).unwrap();
        assert!(diary.contains("| 40% | 在调乱斗躲子弹 第二行 |"), "{diary}");
        assert!(diary.contains("先读文档，分四步"));
        assert!(diary.contains("- 局数：已跑 0 局"));
        assert!(diary.contains("省钱档"));
        assert!(ledger.status().started_ms.is_some(), "a report starts the clock");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_estimate_follows_the_pace_of_the_latest_report() {
        // 20 minutes in at 40 %: 50 minutes in all, 30 to go when read at once.
        let min = 60_000;
        assert_eq!(eta_ms(0, 20 * min, 40, 20 * min), Some(30 * min as i64));
        assert_eq!(eta_ms(0, 20 * min, 40, 25 * min), Some(25 * min as i64));
        assert_eq!(eta_ms(0, 20 * min, 4, 20 * min), None);
        assert_eq!(eta_ms(0, 20 * min, 100, 20 * min), None);
        assert_eq!(eta_ms(0, 30_000, 40, 30_000), None, "too early to tell");
        assert_eq!(span_text(65_000), "1 分 05 秒");
        assert_eq!(span_text(3_780_000), "1 小时 03 分");
    }

    #[test]
    fn saver_parallel_slots_enforce_limit_and_release() {
        let root = temp_root("parallel4");
        fs::write(
            root.join(BUDGET_FILE),
            r#"{"tier":"saver","max_minutes":30,"max_parallel":4}"#,
        )
        .unwrap();
        let ledger = Ledger::open(&root).unwrap().unwrap();
        assert_eq!(ledger.status().max_parallel, Some(4));
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(ledger.begin(&start(1), false).unwrap());
        }
        assert!(
            ledger.begin(&start(1), false).is_err(),
            "5th concurrent game must be blocked when max_parallel=4"
        );
        held.pop();
        let fifth = ledger.begin(&start(1), false).unwrap();
        drop(fifth);
        drop(held);
        let _ = fs::remove_dir_all(&root);
    }
}
