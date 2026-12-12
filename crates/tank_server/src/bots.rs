//! Built-in & community subprocess bot catalog shared across HTTP `/api/bots`, `/api/mods`, and room matches.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use crate::mods;
use crate::telemetry::push_json_escaped;

/// Starting `bot_kind` assigned to dynamically discovered community bots in `mods/bots/<id>/bot.json`.
/// Built-in bots occupy `0..=4`; community bots occupy `10..=73` so invalid kinds like `99` stay rejected.
pub(crate) const COMMUNITY_BOT_KIND_BASE: u8 = 10;
const MAX_COMMUNITY_BOTS: usize = 64;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BotExecution {
    Laika,
    BuiltinPython {
        script_path: Option<PathBuf>,
        embedded_kind: u8,
    },
    CommunityCommand {
        command: Vec<String>,
        working_dir: PathBuf,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResolvedBotSpec {
    pub kind: u8,
    pub id: String,
    pub name: String,
    pub title: String,
    pub desc: String,
    pub color: String,
    pub author: String,
    pub version: String,
    pub builtin: bool,
    pub available: bool,
    pub execution: BotExecution,
}

#[allow(dead_code)]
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
            if ancestor.join("bots").is_dir() || ancestor.join("mods").is_dir() {
                return ancestor.to_path_buf();
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            if parent.join("mods").is_dir() || parent.join("bots").is_dir() {
                return parent.to_path_buf();
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        return cwd;
    }
    PathBuf::from(".")
}

pub(crate) fn script_path(repo_root: &Path, entry: &BotCatalogEntry) -> Option<PathBuf> {
    entry.script_rel.map(|rel| repo_root.join(rel))
}

pub(crate) fn is_available(repo_root: &Path, entry: &BotCatalogEntry) -> bool {
    if tank_arena::builtin_bots::EmbeddedBotKind::from_server_kind(entry.kind).is_some() {
        return true;
    }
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

fn builtin_to_resolved(repo_root: &Path, entry: &BotCatalogEntry) -> ResolvedBotSpec {
    let execution = if entry.kind == 0 {
        BotExecution::Laika
    } else {
        BotExecution::BuiltinPython {
            script_path: script_path(repo_root, entry),
            embedded_kind: entry.kind,
        }
    };
    ResolvedBotSpec {
        kind: entry.kind,
        id: entry.id.to_string(),
        name: entry.name.to_string(),
        title: entry.title.to_string(),
        desc: entry.desc.to_string(),
        color: String::new(),
        author: "Pure 4399".to_string(),
        version: "4.0".to_string(),
        builtin: true,
        available: is_available(repo_root, entry),
        execution,
    }
}

/// Lists all built-in bots (`0..=4`) followed by dynamically discovered community bots
/// from `<repo_root>/mods/bots/<id>/bot.json` (`10..`).
pub(crate) fn list_all_bots(repo_root: &Path) -> Vec<ResolvedBotSpec> {
    let mut list: Vec<ResolvedBotSpec> = BOT_CATALOG
        .iter()
        .map(|entry| builtin_to_resolved(repo_root, entry))
        .collect();

    for (idx, bot_mod) in mods::discover_community_bots(repo_root)
        .into_iter()
        .take(MAX_COMMUNITY_BOTS)
        .enumerate()
    {
        let kind = COMMUNITY_BOT_KIND_BASE.saturating_add(idx as u8);
        let title = if bot_mod.author.is_empty() {
            "社区自定义 Bot".to_string()
        } else {
            format!("社区 Bot · {}", bot_mod.author)
        };
        list.push(ResolvedBotSpec {
            kind,
            id: bot_mod.id,
            name: bot_mod.name,
            title,
            desc: bot_mod.description,
            author: bot_mod.author,
            color: bot_mod.color,
            version: bot_mod.version,
            builtin: false,
            available: bot_mod.available,
            execution: BotExecution::CommunityCommand {
                command: bot_mod.command,
                working_dir: bot_mod.working_dir,
            },
        });
    }
    list
}

/// Resolves a bot specification by numeric `bot_kind` (built-in `0..=4` or community `10..`).
pub(crate) fn resolve_bot_spec(repo_root: &Path, kind: u8) -> Option<ResolvedBotSpec> {
    if let Some(entry) = lookup_bot(kind) {
        return Some(builtin_to_resolved(repo_root, entry));
    }
    list_all_bots(repo_root)
        .into_iter()
        .find(|spec| spec.kind == kind)
}

/// Resolves a bot specification by string `id` (built-in or community).
#[allow(dead_code)]
pub(crate) fn resolve_bot_spec_by_id(repo_root: &Path, id: &str) -> Option<ResolvedBotSpec> {
    list_all_bots(repo_root)
        .into_iter()
        .find(|spec| spec.id.eq_ignore_ascii_case(id))
}

/// Formats an argv slice into a `tank_arena::split_command_args`-compatible command string.
pub(crate) fn format_command_line(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_command_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_command_arg(arg: &str) -> String {
    let needs_quotes = arg.is_empty()
        || arg
            .chars()
            .any(|c| c.is_ascii_whitespace() || c == '"');
    if !needs_quotes {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

pub(crate) fn bots_catalog_json(repo_root: &Path) -> String {
    let all = list_all_bots(repo_root);
    let mut out = String::from("{\"bots\":[");
    for (idx, entry) in all.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"kind\":{},\"id\":", entry.kind);
        push_json_escaped(&mut out, &entry.id);
        out.push_str(",\"name\":");
        push_json_escaped(&mut out, &entry.name);
        out.push_str(",\"title\":");
        push_json_escaped(&mut out, &entry.title);
        out.push_str(",\"desc\":");
        push_json_escaped(&mut out, &entry.desc);
        out.push_str(",\"author\":");
        push_json_escaped(&mut out, &entry.author);
        out.push_str(",\"version\":");
        push_json_escaped(&mut out, &entry.version);
        let _ = write!(
            out,
            ",\"builtin\":{},\"available\":{}}}",
            entry.builtin, entry.available
        );
    }
    out.push_str("]}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn quote_and_split_round_trip() {
        let args = vec![
            "python".to_string(),
            r"C:\My Mods\demo bot\bot.py".to_string(),
            "--tag".to_string(),
            "hello \"world\"".to_string(),
        ];
        let cmd = format_command_line(&args);
        let parsed = tank_arena::split_command_args(&cmd);
        assert_eq!(parsed, args);
    }

    #[test]
    fn resolve_bot_spec_discovers_builtin_and_community_bots() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("tank_bots_spec_test_{nanos}"));
        let bot_dir = root.join("mods").join("bots").join("alpha_bot");
        fs::create_dir_all(&bot_dir).unwrap();
        fs::write(bot_dir.join("bot.py"), "print('{}')\n").unwrap();
        fs::write(
            bot_dir.join("bot.json"),
            r#"{"id":"alpha_bot","name":"AlphaBot","author":"Alice","version":"1.0","description":"Custom","command":["python","bot.py"]}"#,
        )
        .unwrap();

        let laika = resolve_bot_spec(&root, 0).expect("laika");
        assert_eq!(laika.id, "laika");
        assert!(laika.builtin);

        let alpha = resolve_bot_spec(&root, COMMUNITY_BOT_KIND_BASE).expect("alpha community bot");
        assert_eq!(alpha.id, "alpha_bot");
        assert_eq!(alpha.name, "AlphaBot");
        assert!(!alpha.builtin);
        assert!(alpha.available);
        match alpha.execution {
            BotExecution::CommunityCommand { command, .. } => {
                assert_eq!(command.len(), 2);
                assert_eq!(command[0], "python");
                assert!(command[1].ends_with("bot.py"));
            }
            other => panic!("expected CommunityCommand, got {other:?}"),
        }

        assert_eq!(
            resolve_bot_spec_by_id(&root, "alpha_bot").map(|s| s.kind),
            Some(COMMUNITY_BOT_KIND_BASE)
        );
        assert!(resolve_bot_spec(&root, 99).is_none());

        let json_str = bots_catalog_json(&root);
        assert!(json_str.contains("\"kind\":0,\"id\":\"laika\",\"name\":\"Laika\""));
        assert!(json_str.contains("\"kind\":10,\"id\":\"alpha_bot\",\"name\":\"AlphaBot\""));

        let _ = fs::remove_dir_all(&root);
    }
}
