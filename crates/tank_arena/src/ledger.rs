//! Training ledger of a black-box package (T23).
//!
//! A package that carries `budget.json` next to its `bin/` folder is a training
//! package. There the arena itself writes every game it plays into
//! `ledger/games.jsonl`, whoever started it, so a budget cannot be dodged by
//! calling the arena directly. In the saver tier the arena also refuses games
//! beyond the budget and runs one game at a time, queueing the rest.
//!
//! `tank_arena progress` lets the bot-writing AI report its own estimate, and
//! every game or report rewrites `进度.html` for the person watching. The page
//! states only what the ledger holds; it gives the AI nothing it does not
//! already have.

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
const LOCK_FILE: &str = "arena.lock";
pub const PAGE_FILE: &str = "进度.html";
/// The same reports as a plain diary, for the hand-in.
pub const DIARY_FILE: &str = "进度记录.md";
const MAX_NOTE_CHARS: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// A fixed number of games, one at a time, no sub-agents.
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub tier: Tier,
    pub max_games: Option<u64>,
    pub used_games: u64,
    pub remaining_games: Option<u64>,
    pub games_started: u64,
    pub games_unfinished: u64,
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

fn now_ms() -> u64 {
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
        if budget.tier == Tier::Saver && budget.max_games.is_none_or(|n| n == 0) {
            return Err(format!("`{}`: the saver tier needs max_games ≥ 1", path.display()));
        }
        Ok(Some(Self { root: root.to_path_buf(), budget }))
    }

    pub fn budget(&self) -> &Budget {
        &self.budget
    }

    fn dir(&self) -> PathBuf {
        self.root.join(LEDGER_DIR)
    }

    pub fn page_path(&self) -> PathBuf {
        self.root.join(PAGE_FILE)
    }

    pub fn status(&self) -> Status {
        let lines = read_lines(&self.dir().join(GAMES_FILE));
        let starts: Vec<&serde_json::Value> =
            lines.iter().filter(|v| v["event"] == "start").collect();
        let used: u64 = starts.iter().map(|v| v["rounds"].as_u64().unwrap_or(1)).sum();
        let ended = lines.iter().filter(|v| v["event"] == "end").count() as u64;
        let max = match self.budget.tier {
            Tier::Saver => self.budget.max_games,
            Tier::Free => None,
        };
        Status {
            tier: self.budget.tier,
            max_games: max,
            used_games: used,
            remaining_games: max.map(|m| m.saturating_sub(used)),
            games_started: starts.len() as u64,
            games_unfinished: (starts.len() as u64).saturating_sub(ended),
        }
    }

    fn lock(&self, wait: bool) -> Result<Option<File>, String> {
        if self.budget.tier != Tier::Saver {
            return Ok(None);
        }
        let dir = self.dir();
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create `{}`: {e}", dir.display()))?;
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
            Err(fs::TryLockError::Error(e)) => return Err(format!("cannot lock `{}`: {e}", path.display())),
        }
        eprintln!("省钱档一次只跑一局：等上一局结束… (saver tier: waiting for the running game to finish)");
        file.lock().map_err(|e| format!("cannot lock `{}`: {e}", path.display()))?;
        Ok(Some(file))
    }

    /// Charges a game before anything starts, so a killed run still counts.
    /// In the saver tier this waits for any running game, then refuses a game
    /// that would go over the budget.
    pub fn begin_game(&self, start: &GameStart) -> Result<GameTicket, String> {
        self.begin(start, true)
    }

    fn begin(&self, start: &GameStart, wait: bool) -> Result<GameTicket, String> {
        let lock = self.lock(wait)?;
        let status = self.status();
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

    /// Records how the game ended and refreshes the progress page.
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
        self.write_page()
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
        let value = serde_json::json!({
            "unix_ms": now_ms(),
            "percent": percent,
            "note": note.trim(),
        });
        append_line(&self.dir().join(PROGRESS_FILE), &value)?;
        self.write_page()
    }

    /// Rewrites `进度.html` and `进度记录.md` in the package root.
    pub fn write_page(&self) -> Result<(), String> {
        let now = now_ms();
        write_atomic(&self.page_path(), &render_page(self, now))?;
        write_atomic(&self.root.join(DIARY_FILE), &render_diary(self, now))
    }
}

fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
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
    let dir = ledger.dir();
    let games = read_lines(&dir.join(GAMES_FILE));
    let reports = read_lines(&dir.join(PROGRESS_FILE));
    let evals = read_lines(&dir.join(EVALS_FILE));
    let status = ledger.status();
    let first = |v: &[serde_json::Value]| v.iter().filter_map(|x| x["unix_ms"].as_u64()).min();
    let start = [first(&games), first(&reports), first(&evals)]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(now);
    let mut d = String::from(
        "# 进度记录\n\n由竞技场自动生成，和 `进度.html` 同一份数据。时间按“开始后”算，开始 = 第一局或第一次报进度。\n\n",
    );
    d.push_str(&format!(
        "- 档位：{}\n- 开始：{}\n- 到这份记录更新时：{}\n",
        status.tier.label(),
        utc_text(start),
        span_text(now.saturating_sub(start))
    ));
    match status.max_games {
        Some(max) => d.push_str(&format!("- 局数：已用 {} / {max} 局\n", status.used_games)),
        None => d.push_str(&format!("- 局数：已跑 {} 局（不限）\n", status.used_games)),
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

fn escape(s: &str) -> String {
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

/// Minutes still to go if the work keeps the pace of the latest report.
pub fn eta_ms(start_ms: u64, report_ms: u64, percent: u8, now: u64) -> Option<i64> {
    if !(5..100).contains(&percent) || report_ms < start_ms {
        return None;
    }
    let spent = (report_ms - start_ms) as f64;
    let total = spent * 100.0 / f64::from(percent);
    Some((total - now.saturating_sub(start_ms) as f64).round() as i64)
}

fn render_page(ledger: &Ledger, now: u64) -> String {
    let dir = ledger.dir();
    let games = read_lines(&dir.join(GAMES_FILE));
    let reports = read_lines(&dir.join(PROGRESS_FILE));
    let evals = read_lines(&dir.join(EVALS_FILE));
    let status = ledger.status();
    let first = |v: &[serde_json::Value]| v.iter().filter_map(|x| x["unix_ms"].as_u64()).min();
    let start = [first(&games), first(&reports), first(&evals)]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(now);
    let last_game = games.iter().filter_map(|v| v["unix_ms"].as_u64()).max();
    let latest = reports.last();
    let pct = latest.and_then(|v| v["percent"].as_u64()).unwrap_or(0).min(100) as u8;
    let note = latest.and_then(|v| v["note"].as_str()).unwrap_or("");
    let report_ms = latest.and_then(|v| v["unix_ms"].as_u64()).unwrap_or(start);
    let full_count = evals.iter().filter(|v| v["kind"] == "full").count();
    let last_eval = evals
        .iter()
        .rev()
        .find(|v| !matches!(v["kind"].as_str(), Some("check" | "debug")));

    let mut h = String::new();
    h.push_str("<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\">");
    h.push_str("<meta http-equiv=\"refresh\" content=\"15\">");
    h.push_str("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">");
    h.push_str(&format!("<title>训练进度 {pct}%</title>"));
    h.push_str(
        "<style>body{font-family:system-ui,-apple-system,\"Segoe UI\",\"PingFang SC\",\"Microsoft YaHei\",sans-serif;\
max-width:760px;margin:28px auto;padding:0 16px;color:#1f2733;background:#fff}\
h1{font-size:22px;margin:0}h2{font-size:17px;margin:28px 0 8px}\
.muted{color:#6b7685;font-size:14px}.big{font-size:44px;font-weight:700;margin-top:14px}\
.note{font-size:18px;margin:2px 0 10px}\
.bar{height:14px;background:#eef1f5;border-radius:7px;overflow:hidden;margin:6px 0 2px}\
.bar>div{height:100%;background:#4c769c}.bar.games>div{background:#9aa6b5}\
table{border-collapse:collapse;width:100%;font-size:15px}\
th,td{border-bottom:1px solid #e6e9ee;padding:7px 4px;text-align:left;vertical-align:top}\
th{font-weight:600;color:#4a5563;white-space:nowrap;width:9em}\
.log th:nth-child(2),.log td:nth-child(2){width:4em}pre{background:#f7f8fa;padding:10px;overflow:auto;font-size:13px;line-height:1.45}</style></head><body>",
    );
    h.push_str(&format!(
        "<h1>训练进度</h1><div class=\"muted\">{} · 每 15 秒自动刷新 · 这页更新于开始后 <span id=\"written\">{}</span></div>",
        status.tier.label(),
        span_text(now.saturating_sub(start))
    ));
    if latest.is_some() {
        h.push_str(&format!(
            "<div class=\"big\">{pct}%</div><div class=\"note\">{}</div>\
<div class=\"bar\"><div style=\"width:{pct}%\"></div></div><div class=\"muted\">这个百分比是 AI 自己估的</div>",
            escape(note)
        ));
    } else {
        h.push_str("<div class=\"big\">—</div><div class=\"note\">AI 还没有报进度</div>");
    }
    h.push_str("<h2>实际数字（竞技场记的）</h2><table>");
    h.push_str(&format!(
        "<tr><th>已经做了</th><td id=\"elapsed\">{}（截至这页更新时）</td></tr>",
        span_text(now.saturating_sub(start))
    ));
    let eta = match eta_ms(start, report_ms, pct, now) {
        _ if pct >= 100 => "AI 报已完成".to_string(),
        Some(ms) if ms > 0 => format!("约 {}（按 AI 最近一次报的进度推算）", span_text(ms as u64)),
        Some(_) => "已超过按进度推算的时间".to_string(),
        None => "进度到 5% 以后才估".to_string(),
    };
    h.push_str(&format!("<tr><th>估计还要</th><td id=\"eta\">{}</td></tr>", escape(&eta)));
    match (status.max_games, status.remaining_games) {
        (Some(max), Some(left)) => {
            let used_pct = (status.used_games.min(max) * 100 / max.max(1)) as u32;
            h.push_str(&format!(
                "<tr><th>已用局数</th><td>{} / {max} 局（还剩 {left} 局）\
<div class=\"bar games\"><div style=\"width:{used_pct}%\"></div></div></td></tr>",
                status.used_games
            ));
        }
        _ => h.push_str(&format!("<tr><th>已跑局数</th><td>{} 局（不限）</td></tr>", status.used_games)),
    }
    h.push_str(&format!("<tr><th>完整评测</th><td>{full_count} 次</td></tr>"));
    if let Some(t) = last_game {
        h.push_str(&format!(
            "<tr><th>最近一局</th><td>开始后 {}</td></tr>",
            span_text(t.saturating_sub(start))
        ));
    }
    if status.games_unfinished > 0 {
        h.push_str(&format!(
            "<tr><th>没跑完的局</th><td>{} 局（正在跑，或被中途打断）</td></tr>",
            status.games_unfinished
        ));
    }
    h.push_str("</table>");
    if let Some(e) = last_eval {
        h.push_str(&format!(
            "<h2>最近一次评测（{} {}）</h2><pre>{}</pre>",
            escape(e["job"].as_str().unwrap_or("")),
            escape(e["version"].as_str().unwrap_or("")),
            escape(e["table"].as_str().unwrap_or(""))
        ));
    }
    if !reports.is_empty() {
        h.push_str("<h2>进度报告</h2><table class=\"log\"><tr><th>时间</th><th>进度</th><th>说明</th></tr>");
        for r in reports.iter().rev() {
            let at = r["unix_ms"].as_u64().unwrap_or(start);
            h.push_str(&format!(
                "<tr><td class=\"clock\" data-ms=\"{at}\">开始后 {}</td><td>{}%</td><td>{}</td></tr>",
                span_text(at.saturating_sub(start)),
                r["percent"].as_u64().unwrap_or(0),
                escape(r["note"].as_str().unwrap_or(""))
            ));
        }
        h.push_str("</table>");
    }
    // Live elapsed time and estimate between refreshes; the text above stands without it.
    h.push_str(&format!(
        "<script>(function(){{var s={start},r={report_ms},p={pct},w={now};\
function t(ms){{ms=Math.max(0,ms);var x=Math.floor(ms/1000),hh=Math.floor(x/3600),m=Math.floor(x/60)%60,c=x%60;\
return hh>0?hh+' 小时 '+(m<10?'0':'')+m+' 分':m+' 分 '+(c<10?'0':'')+c+' 秒';}}\
var n=Date.now(),e=document.getElementById('elapsed'),a=document.getElementById('eta');\
e.textContent=t(n-s)+(n-w>60000?'（这页 '+t(n-w)+' 前更新，可能没在跑了）':'');\
if(p>=5&&p<100&&r>=s){{var left=(r-s)*100/p-(n-s);\
a.textContent=left>0?'约 '+t(left)+'（按 AI 最近一次报的进度推算）':'已超过按进度推算的时间';}}\
var c=document.querySelectorAll('.clock');for(var i=0;i<c.length;i++){{var d=new Date(+c[i].getAttribute('data-ms'));\
c[i].textContent=d.toLocaleTimeString()+'（开始后 '+t(d-s)+'）';}}}})();</script>",
    ));
    h.push_str("</body></html>\n");
    h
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
        assert!(Ledger::open(&root).is_err(), "saver needs a game count");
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
        assert!(ledger.begin_game(&start(1)).is_err());
        assert!(ledger.page_path().exists());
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
    fn progress_reports_land_on_the_page_escaped() {
        let root = temp_root("page");
        fs::write(root.join(BUDGET_FILE), r#"{"tier":"saver","max_games":400}"#).unwrap();
        let ledger = Ledger::open(&root).unwrap().unwrap();
        assert!(ledger.record_progress(101, "x").is_err());
        ledger.record_progress(0, "先读文档，分四步").unwrap();
        ledger.record_progress(40, "在调<乱斗>躲子弹\n").unwrap();
        let page = fs::read_to_string(ledger.page_path()).unwrap();
        assert!(page.contains("40%"));
        assert!(page.contains("在调&lt;乱斗&gt;躲子弹"));
        assert!(page.contains("先读文档，分四步"));
        assert!(page.contains("0 / 400 局"));
        assert!(page.contains("省钱档"));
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
        assert_eq!(span_text(65_000), "1 分 05 秒");
        assert_eq!(span_text(3_780_000), "1 小时 03 分");
    }
}
