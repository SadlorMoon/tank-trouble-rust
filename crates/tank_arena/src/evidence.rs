//! Round-level evidence: post-step authoritative events, not inferred key presses.
use serde::{Deserialize, Serialize};
use tank_core::{Battle, DropAttempt, SimEvent};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemEvent {
    pub tick: u64,
    pub kind: String,
    pub item: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seat: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub victim: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoundEvidence {
    pub round: u64,
    pub seed: u64,
    pub initial_checksum: String,
    pub mode: String,
    pub item_mode: Option<String>,
    pub opening_items: Vec<String>,
    pub ticks: u64,
    pub scores: Vec<u64>,
    pub first_death: Option<u64>,
    pub events: Vec<ItemEvent>,
    pub attempts: Vec<(u64, String)>,
}

impl RoundEvidence {
    pub(crate) fn new(b: &Battle, round: u64, seed: u64) -> Self {
        let mut out = Self {
            round,
            seed,
            initial_checksum: format!("{:016x}", b.state_checksum()),
            mode: b.mode().name().into(),
            item_mode: b.mode().item_mode().map(str::to_owned),
            opening_items: b
                .opening_items()
                .iter()
                .map(|v| v.sdk_name().into())
                .collect(),
            ticks: 0,
            scores: vec![],
            first_death: None,
            events: vec![],
            attempts: vec![],
        };
        out.observe(b);
        out
    }
    pub(crate) fn observe(&mut self, b: &Battle) {
        let tick = b.tick();
        if let Some(drop) = b.last_drop_attempt() {
            self.attempts.push((
                tick,
                match drop {
                    DropAttempt::Full => "full".into(),
                    DropAttempt::NoPosition => "no_position".into(),
                    DropAttempt::Placed(n) => format!("placed:{n}"),
                },
            ));
        }
        for event in b.last_events() {
            let (kind, item, seat, target) = match *event {
                SimEvent::CrateSpawned { reward, .. } => ("spawn", reward.sdk_name(), None, None),
                SimEvent::CratePicked { reward, picker, .. } => {
                    ("pick", reward.sdk_name(), Some(picker), None)
                }
                SimEvent::WeaponFired { owner, weapon, .. } => {
                    ("use", crate::weapon_to_str(weapon), Some(owner), None)
                }
                SimEvent::ToroChargeStart { owner, .. } => ("use", "el_toro", Some(owner), None),
                SimEvent::ShieldHit { owner, .. } => ("absorb", "shield", Some(owner), None),
                SimEvent::Kill {
                    owner,
                    victim,
                    weapon,
                } => {
                    self.first_death.get_or_insert(tick);
                    ("kill", weapon.as_sdk_str(), Some(owner), Some(victim))
                }
                _ => continue,
            };
            self.events.push(ItemEvent {
                tick,
                kind: kind.into(),
                item: item.into(),
                seat,
                victim: target,
            });
        }
    }
    pub(crate) fn finish(&mut self, b: &Battle) {
        self.ticks = b.tick();
        self.scores = b.scores().to_vec();
    }
}
