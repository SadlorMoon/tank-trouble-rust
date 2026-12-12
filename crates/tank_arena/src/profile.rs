//! Optional local manifest. Never take commands or arbitrary JSON into a wire/recording type.
use crate::BotSpec;
use std::path::{Path, PathBuf};
use tank_core::BotProfile;

pub fn profile_for(spec: &BotSpec, dir: Option<&Path>) -> Option<BotProfile> {
    let BotSpec::Command(cmd) = spec else {
        return None;
    };
    let directory = if let Some(p) = dir {
        p.to_owned()
    } else {
        let args = crate::split_command_args(cmd);
        let entry = args
            .iter()
            .take(3)
            .find(|p| p.ends_with(".py") || p.ends_with(".js"))
            .or_else(|| args.first())?;
        let path = PathBuf::from(entry);
        if !path.is_file() {
            return None;
        }
        path.parent()?.to_owned()
    };
    let file = directory.join("bot.json");
    let metadata = std::fs::symlink_metadata(&file).ok()?;
    if !metadata.is_file() || metadata.len() > 16 * 1024 {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let key = |field: &str| v.get(field).and_then(|x| x.as_str()).unwrap_or_default();
    let info = BotProfile::new(key("name"), key("author"), key("version"), key("color"));
    (info != BotProfile::default()).then_some(info)
}
