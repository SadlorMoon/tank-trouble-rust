//! One progress page for every training folder on this computer (T23, user 12-16).
//!
//! `tank_arena overview` is for the person watching, not for the bot-writing AI.
//! It looks for training folders (a `budget.json` beside a `ledger/` folder)
//! under the home folder and the current folder, and writes one white page with
//! a card per run, laid out by how many there are. It only reads the ledgers and
//! never starts a run's clock.

use crate::ledger::{escape, eta_ms, span_text, utc_text, write_atomic, Ledger, Status, BUDGET_FILE, LEDGER_DIR};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Written in the current folder unless `--out` says otherwise.
pub const OVERVIEW_FILE: &str = "进度总览.html";
/// Runs quiet for longer than this stay off the page unless `--all`.
pub const RECENT_MS: u64 = 12 * 3600 * 1000;
/// Seconds between rewrites with `--watch`; the page reloads itself as often.
pub const REFRESH_SECS: u64 = 10;
/// Folder levels searched below each root.
const SCAN_DEPTH: usize = 3;
/// Big or system folders that never hold a training folder.
const SKIP: [&str; 8] = [
    "AppData",
    "Library",
    "node_modules",
    "target",
    "Windows",
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
];
/// Reports shown on each card; the rest are behind “全部进度报告”.
const RECENT_REPORTS: usize = 3;

/// The home folder and the current folder.
pub fn default_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        roots.push(PathBuf::from(home));
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    roots
}

fn is_run(dir: &Path) -> bool {
    dir.join(BUDGET_FILE).is_file() && dir.join(LEDGER_DIR).is_dir()
}

fn scan(dir: &Path, depth: usize, found: &mut BTreeMap<PathBuf, PathBuf>) {
    if is_run(dir) {
        let key = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        found.entry(key).or_insert_with(|| dir.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        // Links and junctions are not followed.
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name.starts_with('$') || SKIP.contains(&name.as_ref()) {
            continue;
        }
        scan(&entry.path(), depth - 1, found);
    }
}

/// Training folders under `roots`, each once.
pub fn find_runs(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = BTreeMap::new();
    for root in roots {
        scan(root, SCAN_DEPTH, &mut found);
    }
    found.into_values().collect()
}

/// What one card shows.
struct Card {
    name: String,
    path: String,
    status: Status,
    reports: Vec<serde_json::Value>,
    full_evals: usize,
    last_eval: Option<serde_json::Value>,
    last_activity: u64,
    game_running: bool,
}

fn card(dir: &Path, now: u64) -> Option<Card> {
    let ledger = Ledger::open(dir).ok()??;
    let status = ledger.status_at(now);
    let games = ledger.games();
    let evals = ledger.evals();
    Some(Card {
        name: dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into_owned()),
        path: dir.display().to_string(),
        game_running: games.last().is_some_and(|g| g["event"] == "start"),
        last_activity: ledger.last_activity_ms().unwrap_or(0),
        reports: ledger.reports(),
        full_evals: evals.iter().filter(|v| v["kind"] == "full").count(),
        last_eval: evals.iter().rev().find(|v| !matches!(v["kind"].as_str(), Some("check" | "debug"))).cloned(),
        status,
    })
}

/// Columns for `n` cards: one row up to three, then as square as it goes.
pub fn columns(n: usize) -> usize {
    match n {
        0 | 1 => 1,
        2 => 2,
        3 => 3,
        4 => 2,
        5 | 6 | 9 => 3,
        _ => 4,
    }
}

/// Writes the page for the runs under `roots`; returns how many cards it shows.
pub fn write_overview(roots: &[PathBuf], out: &Path, all: bool, now: u64) -> Result<usize, String> {
    let mut cards: Vec<Card> = find_runs(roots).iter().filter_map(|d| card(d, now)).collect();
    let before = cards.len();
    if !all {
        cards.retain(|c| now.saturating_sub(c.last_activity) <= RECENT_MS);
    }
    cards.sort_by_key(|c| (c.status.started_ms.unwrap_or(u64::MAX), c.name.clone()));
    write_atomic(out, &render(&cards, before - cards.len(), now))?;
    Ok(cards.len())
}

fn chip(c: &Card, now: u64) -> (&'static str, String) {
    let quiet = now.saturating_sub(c.last_activity);
    let pct = c.reports.last().and_then(|r| r["percent"].as_u64());
    if pct == Some(100) {
        ("done", "AI 报已完成".into())
    } else if c.status.remaining_ms == Some(0) {
        ("stop", "限时已到".into())
    } else if c.game_running && quiet < 10 * 60_000 {
        ("live", "正在跑对局".into())
    } else if quiet < 5 * 60_000 {
        ("live", "进行中".into())
    } else {
        ("idle", format!("{} 没动静", span_text(quiet)))
    }
}

/// The estimate from the AI's own pace, never past the time limit.
fn eta_text(pct: u8, eta: Option<i64>, remaining_ms: Option<u64>) -> String {
    if pct >= 100 {
        return "AI 报已完成".into();
    }
    if remaining_ms == Some(0) {
        return "限时已到，不能再开局".into();
    }
    match (eta, remaining_ms) {
        (Some(ms), Some(left)) if ms > 0 && left < ms as u64 => format!("约 {}（到限时）", span_text(left)),
        (Some(ms), _) if ms > 0 => format!("约 {}", span_text(ms as u64)),
        (Some(_), _) => "已超过按进度推算的时间".into(),
        (None, _) => "还估不出来（进度过 5%、开始满 1 分钟后才估）".into(),
    }
}

fn render_card(c: &Card, now: u64) -> String {
    let s = &c.status;
    let start = s.started_ms.unwrap_or(now);
    let latest = c.reports.last();
    let pct = latest.and_then(|v| v["percent"].as_u64()).unwrap_or(0).min(100) as u8;
    let report_ms = latest.and_then(|v| v["unix_ms"].as_u64()).unwrap_or(start);
    let limit_ms = s.max_minutes.map_or(0, |m| m * 60_000);
    let (chip_class, chip_text) = chip(c, now);
    let mut h = format!(
        "<section class=\"card\" data-start=\"{start}\" data-limit=\"{limit_ms}\" data-report=\"{report_ms}\" data-pct=\"{pct}\">\
<h2>{}<span class=\"chip {chip_class}\">{}</span></h2>\
<div class=\"muted\" title=\"{}\">{} · 开始于 <span class=\"clock\" data-ms=\"{start}\">{}</span></div>",
        escape(&c.name),
        escape(&chip_text),
        escape(&c.path),
        s.tier.label(),
        utc_text(start)
    );
    match latest {
        Some(r) => h.push_str(&format!(
            "<div class=\"big\">{pct}%</div><div class=\"note\">{}</div><div class=\"bar\"><div style=\"width:{pct}%\"></div></div>",
            escape(r["note"].as_str().unwrap_or(""))
        )),
        None => h.push_str("<div class=\"big\">—</div><div class=\"note\">AI 还没有报进度</div>"),
    }
    h.push_str("<table>");
    h.push_str(&format!("<tr><th>已用时间</th><td class=\"elapsed\">{}</td></tr>", span_text(s.used_ms)));
    if let (Some(max), Some(left)) = (s.max_minutes, s.remaining_ms) {
        let used_pct = (s.used_ms.min(limit_ms) * 100 / limit_ms.max(1)) as u32;
        h.push_str(&format!(
            "<tr><th>限时</th><td><span class=\"left\">还剩 {}</span>（共 {max} 分钟）\
<div class=\"bar time\"><div style=\"width:{used_pct}%\"></div></div></td></tr>",
            span_text(left)
        ));
    }
    let eta = eta_text(pct, eta_ms(start, report_ms, pct, now), s.remaining_ms);
    h.push_str(&format!("<tr><th>估计还要</th><td class=\"eta\">{}</td></tr>", escape(&eta)));
    let games = match s.max_games {
        Some(max) => format!("{} / {max} 局", s.used_games),
        None => format!("{} 局", s.used_games),
    };
    h.push_str(&format!(
        "<tr><th>对局</th><td>{games}，完整评测 {} 次</td></tr>\
<tr><th>最近动静</th><td class=\"ago\" data-ms=\"{}\">{} 前</td></tr></table>",
        c.full_evals,
        c.last_activity,
        span_text(now.saturating_sub(c.last_activity))
    ));
    if !c.reports.is_empty() {
        let row = |r: &serde_json::Value| {
            let at = r["unix_ms"].as_u64().unwrap_or(start);
            format!(
                "<tr><td class=\"clock\" data-ms=\"{at}\">开始后 {}</td><td>{}%</td><td>{}</td></tr>",
                span_text(at.saturating_sub(start)),
                r["percent"].as_u64().unwrap_or(0),
                escape(r["note"].as_str().unwrap_or(""))
            )
        };
        h.push_str("<table class=\"log\">");
        for r in c.reports.iter().rev().take(RECENT_REPORTS) {
            h.push_str(&row(r));
        }
        h.push_str("</table>");
        if c.reports.len() > RECENT_REPORTS {
            h.push_str(&format!(
                "<details data-key=\"{}#log\"><summary>全部进度报告（{} 条）</summary><table class=\"log\">",
                escape(&c.path),
                c.reports.len()
            ));
            for r in c.reports.iter().rev() {
                h.push_str(&row(r));
            }
            h.push_str("</table></details>");
        }
    }
    if let Some(e) = &c.last_eval {
        h.push_str(&format!(
            "<details data-key=\"{}#eval\"><summary>最近一次评测：{} {}</summary><pre>{}</pre></details>",
            escape(&c.path),
            escape(e["job"].as_str().unwrap_or("")),
            escape(e["version"].as_str().unwrap_or("")),
            escape(e["table"].as_str().unwrap_or(""))
        ));
    }
    h.push_str("</section>");
    h
}

fn render(cards: &[Card], hidden: usize, now: u64) -> String {
    let cols = columns(cards.len());
    let mut h = String::new();
    h.push_str("<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\">");
    h.push_str(&format!("<noscript><meta http-equiv=\"refresh\" content=\"{REFRESH_SECS}\"></noscript>"));
    h.push_str("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">");
    h.push_str(&format!("<title>训练进度（{} 个）</title>", cards.len()));
    h.push_str(
        "<style>body{font-family:system-ui,-apple-system,\"Segoe UI\",\"PingFang SC\",\"Microsoft YaHei\",sans-serif;\
margin:0;padding:20px 24px;color:#1f2733;background:#fff}\
header{display:flex;flex-wrap:wrap;align-items:baseline;gap:6px 16px;margin:0 auto 16px}\
h1{font-size:22px;margin:0}.muted{color:#6b7685;font-size:14px}\
.grid{display:grid;grid-template-columns:repeat(var(--cols),minmax(0,1fr));gap:16px;margin:0 auto}\
.one,header.one{max-width:820px}\
.card{border:1px solid #e3e7ec;border-radius:10px;padding:14px 16px;min-width:0}\
.card h2{font-size:18px;margin:0;overflow-wrap:anywhere}\
.chip{display:inline-block;font-size:13px;font-weight:500;padding:1px 8px;border-radius:10px;margin-left:8px;vertical-align:2px;background:#eef1f5;color:#4a5563}\
.chip.live{background:#e5eef6;color:#2f5b80}.chip.done{background:#e8f3ea;color:#2e6b3a}.chip.stop{background:#f7ece6;color:#8a4b2a}\
.big{font-size:40px;font-weight:700;margin-top:8px;line-height:1.15}.dense .big{font-size:32px}\
.note{font-size:16px;margin:2px 0 8px;overflow-wrap:anywhere}\
.bar{height:10px;background:#eef1f5;border-radius:5px;overflow:hidden;margin:4px 0}\
.bar>div{height:100%;background:#4c769c}.bar.time>div{background:#9aa6b5}\
table{border-collapse:collapse;width:100%;font-size:14px;margin-top:6px}\
th,td{border-bottom:1px solid #eef0f3;padding:5px 3px;text-align:left;vertical-align:top}\
th{font-weight:600;color:#4a5563;white-space:nowrap;width:5em}\
.log td{font-size:13px}.log td:first-child{white-space:nowrap;color:#6b7685;width:1%;padding-right:10px}\
.log td:nth-child(2){white-space:nowrap;width:1%;padding-right:10px}\
details summary{cursor:pointer;color:#4a5563;font-size:14px;margin-top:8px}\
pre{background:#f7f8fa;padding:8px;overflow:auto;font-size:12px;line-height:1.4;margin:6px 0 0}\
.empty{max-width:820px;margin:40px auto;font-size:16px;line-height:1.7}\
@media (max-width:720px){.grid{grid-template-columns:1fr}body{padding:14px}}</style></head><body>",
    );
    let one = if cols == 1 { " one" } else { "" };
    h.push_str(&format!(
        "<header class=\"{one}\"><h1>训练进度</h1><span class=\"muted\">{} 个训练 · 每 {REFRESH_SECS} 秒自动刷新 · \
页面写于 <span id=\"written\" data-ms=\"{now}\">{}</span></span></header>",
        cards.len(),
        utc_text(now)
    ));
    if cards.is_empty() {
        h.push_str(
            "<div class=\"empty\">还没找到在跑的训练。<br>训练目录要放在用户文件夹下面（最多往下三层），\
AI 第一次报进度或开第一局以后，这里就会出现。</div>",
        );
    } else {
        let dense = if cols >= 3 { " dense" } else { "" };
        h.push_str(&format!("<main class=\"grid{one}{dense}\" style=\"--cols:{cols}\">"));
        for c in cards {
            h.push_str(&render_card(c, now));
        }
        h.push_str("</main>");
    }
    if hidden > 0 {
        h.push_str(&format!(
            "<p class=\"muted\" style=\"text-align:center\">另有 {hidden} 个训练 12 小时内没动静，没显示（命令加 --all 可以显示）。</p>"
        ));
    }
    // Live clocks between rewrites, and the open/closed state of each <details>
    // across reloads. Without the script the page still has every number.
    h.push_str(&format!(
        "<script>(function(){{var R={REFRESH_SECS}*1000,K='tank-overview-open';\
function t(ms){{ms=Math.max(0,ms);var x=Math.floor(ms/1000),hh=Math.floor(x/3600),m=Math.floor(x/60)%60,c=x%60;\
return hh>0?hh+' 小时 '+(m<10?'0':'')+m+' 分':m+' 分 '+(c<10?'0':'')+c+' 秒';}}\
var open={{}};try{{open=JSON.parse(sessionStorage.getItem(K)||'{{}}');}}catch(e){{}}\
var ds=document.querySelectorAll('details[data-key]');for(var i=0;i<ds.length;i++){{\
if(open[ds[i].getAttribute('data-key')])ds[i].open=true;\
ds[i].addEventListener('toggle',function(){{open[this.getAttribute('data-key')]=this.open;\
try{{sessionStorage.setItem(K,JSON.stringify(open));}}catch(e){{}}}});}}\
var w=document.getElementById('written'),wm=+w.getAttribute('data-ms');\
function tick(){{var n=Date.now();\
w.textContent=new Date(wm).toLocaleTimeString()+(n-wm>60000?'（'+t(n-wm)+' 前，看进度的窗口可能关了）':'');\
var cs=document.querySelectorAll('.card');for(var i=0;i<cs.length;i++){{var c=cs[i],s=+c.getAttribute('data-start'),\
L=+c.getAttribute('data-limit'),r=+c.getAttribute('data-report'),p=+c.getAttribute('data-pct');\
c.querySelector('.elapsed').textContent=t(n-s);var l=c.querySelector('.left');if(l&&L>0)l.textContent='还剩 '+t(L-(n-s));\
var a=c.querySelector('.ago');a.textContent=t(n-(+a.getAttribute('data-ms')))+' 前';\
var e=c.querySelector('.eta'),lim=L>0?L-(n-s):Infinity;if(p<100&&L>0&&lim<=0)e.textContent='限时已到，不能再开局';\
else if(p>=5&&p<100&&r-s>=60000){{var left=(r-s)*100/p-(n-s);\
e.textContent=left<=0?'已超过按进度推算的时间':lim<left?'约 '+t(lim)+'（到限时）':'约 '+t(left);}}}}}}\
var k=document.querySelectorAll('.clock');for(var i=0;i<k.length;i++){{var d=new Date(+k[i].getAttribute('data-ms'));\
k[i].textContent=d.toLocaleTimeString()+(k[i].tagName==='TD'?'':'（'+d.toLocaleDateString()+'）');}}\
tick();setInterval(tick,1000);setTimeout(function(){{location.reload();}},R);}})();</script>"
    ));
    h.push_str("</body></html>\n");
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("tank_overview_{name}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn columns_follow_how_many_runs_are_open() {
        let cols: Vec<usize> = (1..=10).map(columns).collect();
        assert_eq!(cols, [1, 2, 3, 2, 3, 3, 4, 4, 3, 4]);
    }

    #[test]
    fn the_overview_finds_every_used_training_folder_and_shows_each_on_one_page() {
        let home = temp("home");
        // Two runs, one a level deeper; a fresh package without a ledger; a hidden folder.
        let a = home.join("blind06-alpha");
        let b = home.join("tests").join("blind06-beta");
        let fresh = home.join("Downloads").join("sdk").join("省钱档");
        let hidden = home.join(".cache").join("run");
        for (dir, budget) in [
            (&a, r#"{"tier":"saver","max_minutes":30}"#),
            (&b, r#"{"tier":"free"}"#),
            (&fresh, r#"{"tier":"saver","max_minutes":30}"#),
            (&hidden, r#"{"tier":"free"}"#),
        ] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join(BUDGET_FILE), budget).unwrap();
        }
        let la = Ledger::open(&a).unwrap().unwrap();
        la.record_progress(30, "在调<乱斗>").unwrap();
        let lb = Ledger::open(&b).unwrap().unwrap();
        lb.record_progress(10, "读完文档").unwrap();
        fs::create_dir_all(hidden.join(LEDGER_DIR)).unwrap();

        let runs = find_runs(std::slice::from_ref(&home));
        assert_eq!(runs.len(), 2, "{runs:?}");
        // Reading never starts a clock or writes into a run.
        assert!(!fresh.join(LEDGER_DIR).exists());

        let out = home.join(OVERVIEW_FILE);
        let now = la.status().started_ms.unwrap() + 60_000;
        assert_eq!(write_overview(std::slice::from_ref(&home), &out, false, now).unwrap(), 2);
        let page = fs::read_to_string(&out).unwrap();
        assert!(page.contains("blind06-alpha") && page.contains("blind06-beta"));
        assert!(page.contains("在调&lt;乱斗&gt;"));
        assert!(page.contains("--cols:2"));
        assert!(page.contains("（共 30 分钟）"), "the saver card shows its limit");
        assert!(page.contains("省钱档") && page.contains("自由档"));

        // A day later both are quiet: hidden unless asked for.
        let later = now + 24 * 3600 * 1000;
        assert_eq!(write_overview(std::slice::from_ref(&home), &out, false, later).unwrap(), 0);
        assert!(fs::read_to_string(&out).unwrap().contains("另有 2 个训练"));
        assert_eq!(write_overview(std::slice::from_ref(&home), &out, true, later).unwrap(), 2);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn a_card_says_when_the_time_is_up_or_the_ai_is_done() {
        let dir = temp("chip");
        fs::write(dir.join(BUDGET_FILE), r#"{"tier":"saver","max_minutes":30}"#).unwrap();
        let ledger = Ledger::open(&dir).unwrap().unwrap();
        ledger.record_progress(50, "half").unwrap();
        let start = ledger.status().started_ms.unwrap();
        let at = |now| card(&dir, now).map(|c| chip(&c, now)).unwrap();
        assert_eq!(at(start + 60_000).0, "live");
        assert_eq!(at(start + 31 * 60_000), ("stop", "限时已到".to_string()));
        assert!(ledger.record_progress(100, "early").is_err());
        let old = start - 28 * 60_000;
        fs::write(
            dir.join(LEDGER_DIR).join(crate::ledger::CLOCK_FILE),
            serde_json::json!({"started_unix_ms": old}).to_string(),
        )
        .unwrap();
        ledger.record_progress(100, "done").unwrap();
        assert_eq!(at(start + 31 * 60_000).1, "AI 报已完成");
        // The estimate follows the AI's pace but never runs past the limit.
        let min: i64 = 60_000;
        let left = 18 * 60_000;
        assert_eq!(eta_text(40, Some(15 * min), Some(left)), "约 15 分 00 秒");
        assert_eq!(eta_text(40, Some(25 * min), Some(left)), "约 18 分 00 秒（到限时）");
        assert_eq!(eta_text(85, Some(2 * min), Some(0)), "限时已到，不能再开局");
        assert_eq!(eta_text(40, Some(25 * min), None), "约 25 分 00 秒");
        assert!(eta_text(3, None, None).starts_with("还估不出来"));
        let _ = fs::remove_dir_all(&dir);
    }
}
