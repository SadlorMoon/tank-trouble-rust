//! Built-in & Python subprocess bot catalog shared across HTTP `/api/bots` and room matches.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug)]
pub(crate) struct BotCatalogEntry {
    pub kind: u8,
    pub id: &'static str,
    pub name: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub script_rel: Option<&'static str>,
}

pub(crate) const BOT_CATALOG: &[BotCatalogEntry] = &[
    BotCatalogEntry {
        kind: 0,
        id: "laika",
        name: "Laika",
        title: "原版 4399 AI",
        desc: "原版闪电反应与寻路AI，本地/联机均可秒开",
        script_rel: None,
    },
    BotCatalogEntry {
        kind: 1,
        id: "master",
        name: "Master4399",
        title: "全武器大师 (S级)",
        desc: "10武器全精通，走位控距与保盾博弈全面",
        script_rel: Some("bots/master_4399_bot.py"),
    },
    BotCatalogEntry {
        kind: 2,
        id: "sniper",
        name: "Sniper",
        title: "折射狙击手",
        desc: "擅长墙面二次反弹与远程几何狙击",
        script_rel: Some("bots/sniper_4399_bot.py"),
    },
    BotCatalogEntry {
        kind: 3,
        id: "rusher",
        name: "Rusher",
        title: "狂暴突击手",
        desc: "高压蛇皮逼近与近战爆发压制",
        script_rel: Some("bots/rusher_4399_bot.py"),
    },
    BotCatalogEntry {
        kind: 4,
        id: "trapper",
        name: "Trapper",
        title: "诡雷控场师",
        desc: "擅长封锁路口、地雷诱杀与卡位拉扯",
        script_rel: Some("bots/trapper_4399_bot.py"),
    },
];

pub(crate) fn lookup_bot(kind: u8) -> Option<&'static BotCatalogEntry> {
    BOT_CATALOG.iter().find(|entry| entry.kind == kind)
}

pub(crate) fn resolve_repo_root(web_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = web_dir {
        if let Ok(canon) = fs::canonicalize(dir) {
            if let Some(parent) = canon.parent() {
                return parent.to_path_buf();
            }
            return canon;
        }
        if let Some(parent) = dir.parent() {
            if !parent.as_os_str().is_empty() {
                return parent.to_path_buf();
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            if ancestor.join("bots").is_dir() {
                return ancestor.to_path_buf();
            }
        }
        return cwd;
    }
    PathBuf::from(".")
}

pub(crate) fn script_path(repo_root: &Path, entry: &BotCatalogEntry) -> Option<PathBuf> {
    entry.script_rel.map(|rel| repo_root.join(rel))
}

pub(crate) fn is_available(repo_root: &Path, entry: &BotCatalogEntry) -> bool {
    match script_path(repo_root, entry) {
        None => true,
        Some(path) => path.is_file(),
    }
}

pub(crate) fn clean_path_for_command(path: &Path) -> String {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        if !rest.starts_with("UNC\\") {
            return rest.to_string();
        }
    }
    s.into_owned()
}

pub(crate) fn bots_catalog_json(repo_root: &Path) -> String {
    let mut out = String::from("{\"bots\":[");
    for (idx, entry) in BOT_CATALOG.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let avail = is_available(repo_root, entry);
        let _ = write!(out, "{{\"kind\":{},\"id\":", entry.kind);
        push_json_escaped(&mut out, entry.id);
        out.push_str(",\"name\":");
        push_json_escaped(&mut out, entry.name);
        out.push_str(",\"title\":");
        push_json_escaped(&mut out, entry.title);
        out.push_str(",\"desc\":");
        push_json_escaped(&mut out, entry.desc);
        let _ = write!(out, ",\"available\":{avail}}}");
    }
    out.push_str("]}");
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
