//! Embedded black-box benchmark bots compiled directly into `tank_arena`.
//! All 4 built-in personas share one compact compressed engine payload (`engine.b64`)
//! and require no external `.py` files on disk at runtime.

const SHARED_ENGINE_B64: &str = include_str!("../assets/bots/engine.b64");
const SHARED_ENGINE_MASK_KEY: u8 = 0x5A;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmbeddedBotKind {
    Master,
    Sniper,
    Rusher,
    Trapper,
}

impl EmbeddedBotKind {
    pub fn from_server_kind(kind: u8) -> Option<Self> {
        match kind {
            1 => Some(Self::Master),
            2 => Some(Self::Sniper),
            3 => Some(Self::Rusher),
            4 => Some(Self::Trapper),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Master => "master",
            Self::Sniper => "sniper",
            Self::Rusher => "rusher",
            Self::Trapper => "trapper",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Master => "Master4399",
            Self::Sniper => "Sniper",
            Self::Rusher => "Rusher",
            Self::Trapper => "Trapper",
        }
    }

    pub fn mask_key(self) -> u8 {
        SHARED_ENGINE_MASK_KEY
    }

    pub fn payload_b64(self) -> &'static str {
        SHARED_ENGINE_B64
    }
}
