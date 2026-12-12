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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SeatRound {
    pub team: Option<u8>,
    pub first_death: Option<u64>,
    pub timeouts: u64,
    pub invalid_replies: u64,
    pub crashed_at: Option<(u64, u64)>,
    pub say_submitted: u64,
    pub say_sent: u64,
    pub say_delivered: u64,
    pub say_received: u64,
    pub friendly_hits: u64,
    pub friendly_kills: u64,
    pub suicides: u64,
}
fn layout_id(b: &Battle) -> String {
    // Independent of scores, actions, controller and item choices. Include the actual wall geometry,
    // rather than relying on the classic presentation checksum (which hashes dimensions only).
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut put = |x: f64| {
        for byte in x.to_bits().to_le_bytes() {
            h = (h ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    };
    for wall in b.snapshot().wall_segments() {
        for v in [wall.start().x, wall.start().y, wall.end().x, wall.end().y] {
            put(v);
        }
    }
    for tank in b.tanks() {
        let p = tank.pose();
        for v in [p.position.x, p.position.y, p.angle_deg] {
            put(v);
        }
    }
    format!("{h:016x}")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoundEvidence {
    pub round: u64,
    pub seed: u64,
    pub initial_checksum: String,
    #[serde(default)]
    pub layout_id: String,
    #[serde(default)]
    pub seats: Vec<SeatRound>,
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
            seats: (0..b.tanks().len())
                .map(|i| SeatRound {
                    team: b.team_of(i),
                    ..Default::default()
                })
                .collect(),
            layout_id: layout_id(b),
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
                SimEvent::ShieldHit { owner, shooter, .. } => {
                    if shooter != owner
                        && b.team_of(owner).is_some()
                        && b.team_of(owner) == b.team_of(shooter)
                    {
                        self.seats[shooter].friendly_hits += 1;
                        self.events.push(ItemEvent {
                            tick,
                            kind: "friendly_shield".into(),
                            item: "bullet".into(),
                            seat: Some(shooter),
                            victim: Some(owner),
                        });
                    }
                    ("absorb", "shield", Some(owner), None)
                }
                SimEvent::Kill {
                    owner,
                    victim,
                    weapon,
                } => {
                    self.first_death.get_or_insert(tick);
                    self.seats[victim].first_death.get_or_insert(tick);
                    if owner == victim {
                        self.seats[owner].suicides += 1;
                    } else if b.team_of(owner).is_some() && b.team_of(owner) == b.team_of(victim) {
                        self.seats[owner].friendly_kills += 1;
                        self.seats[owner].friendly_hits += 1;
                    }
                    if let Some((w, e)) = b.held_on_death(victim) {
                        for item in [
                            Some(tank_core::CrateReward::Weapon(w)),
                            e.map(tank_core::CrateReward::Equipment),
                        ]
                        .into_iter()
                        .flatten()
                        {
                            if tank_core::ITEMS.contains(&item) {
                                self.events.push(ItemEvent {
                                    tick,
                                    kind: "held_death".into(),
                                    item: item.sdk_name().into(),
                                    seat: Some(victim),
                                    victim: None,
                                });
                            }
                        }
                    }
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
