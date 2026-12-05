//! Embedded black-box benchmark bots compiled directly into `tank_arena`.
//! No external `.py` bot files are required at runtime.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmbeddedBotKind {
    Master,
    Sniper,
    Rusher,
    Trapper,
}

impl EmbeddedBotKind {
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
        match self {
            Self::Master => 0x5A,
            Self::Sniper => 0xA3,
            Self::Rusher => 0x3C,
            Self::Trapper => 0xC9,
        }
    }

    pub fn payload_b64(self) -> &'static str {
        match self {
            Self::Master => include_str!("../assets/bots/master.b64"),
            Self::Sniper => include_str!("../assets/bots/sniper.b64"),
            Self::Rusher => include_str!("../assets/bots/rusher.b64"),
            Self::Trapper => include_str!("../assets/bots/trapper.b64"),
        }
    }
}
