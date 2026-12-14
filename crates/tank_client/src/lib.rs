//! Platform-independent Pure 4399 Rust client core (`Painter` contract, PNG skin decoding,
//! 19-color tint compositing, buffered keyboard state machine, frame interpolation, VFX,
//! light-stage 4399 renderer, and T6.0 8-tank busy benchmark harness).

#![forbid(unsafe_code)]

pub use tank_core::MatchMode;
pub mod assets;
pub mod audio;
pub mod bullet_trails;
pub mod busy_scene;
pub mod input;
pub mod interpolate;
pub mod mouse;
pub mod net_client;
pub mod portraits;
pub mod painter;
pub mod render;
pub mod replay_player;
pub mod seat_feed;
pub mod session;
pub mod spectator_hud;
pub mod touch;
pub mod ui;
pub mod vfx;
pub mod vfx_showcase;

use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct RawAssetPack {
    pub files: BTreeMap<String, Vec<u8>>,
}

impl RawAssetPack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, rel_path: impl Into<String>, bytes: Vec<u8>) {
        let normalized = normalize_rel_path(&rel_path.into());
        if !normalized.is_empty() {
            self.files.insert(normalized, bytes);
        }
    }

    pub fn get(&self, rel_path: &str) -> Option<&[u8]> {
        if let Some(bytes) = self.files.get(rel_path) {
            return Some(bytes.as_slice());
        }
        let normalized = normalize_rel_path(rel_path);
        self.files.get(&normalized).map(Vec::as_slice)
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_from_dir(dir: &std::path::Path) -> std::io::Result<Self> {
        fn visit_dir(
            root: &std::path::Path,
            current: &std::path::Path,
            pack: &mut RawAssetPack,
        ) -> std::io::Result<()> {
            for entry in std::fs::read_dir(current)? {
                let entry = entry?;
                let path = entry.path();
                let file_type = entry.file_type()?;
                if file_type.is_dir() {
                    visit_dir(root, &path, pack)?;
                } else if file_type.is_file() {
                    if let Ok(rel) = path.strip_prefix(root) {
                        let rel_str = rel
                            .components()
                            .filter_map(|c| c.as_os_str().to_str())
                            .collect::<Vec<_>>()
                            .join("/");
                        if !rel_str.is_empty() {
                            let bytes = std::fs::read(&path)?;
                            pack.insert(rel_str, bytes);
                        }
                    }
                }
            }
            Ok(())
        }

        let mut pack = Self::new();
        visit_dir(dir, dir, &mut pack)?;
        Ok(pack)
    }
}

fn normalize_rel_path(path: &str) -> String {
    let mut replaced = path.trim().replace('\\', "/");
    while let Some(rest) = replaced.strip_prefix("./") {
        replaced = rest.to_owned();
    }
    while let Some(rest) = replaced.strip_prefix('/') {
        replaced = rest.to_owned();
    }
    replaced
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BusyFrameCounts {
    pub tanks: u32,
    pub projectiles: u32,
    pub clouds: u32,
    pub sparks: u32,
    pub mines: u32,
    pub lasers: u32,
    pub death_rays: u32,
}

pub fn default_4399_skin_paths() -> &'static [&'static str] {
    assets::DEFAULT_4399_SKIN_PATHS
}

pub use busy_scene::BusyBenchHarness;
pub use mouse::{MouseController, MouseMode, MouseTickOutput};
pub use session::{DuelPreset, FramePacing, GameSession, MatchSetup, RoundOutcome, SlotRole};
pub use ui::{ClientApp, MenuTab, PointerCursor};
pub use vfx::DeathRayRenderStyle;
pub use vfx_showcase::{ShowcaseEffect, VfxShowcase};
