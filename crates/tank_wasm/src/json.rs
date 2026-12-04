//! Zero-dependency JSON writer and RenderSnapshot serializer for `tank_wasm`.

use std::fmt::Write as _;

use tank_core::{
    AirdropReward, EquipmentKind, EquipmentSnapshot, Point, ProjectileKind, RenderSnapshot,
    RoundPhase, TankId, TeamPing, TeamPingKind, ToroPhase, WeaponKind,
};
use tank_net::{LobbySeat, RoomConfig, SeatRole};

/// Fast zero-dependency JSON builder backed by a reusable `String` / `Vec<u8>`.
pub struct JsonWriter {
    buf: String,
}

impl JsonWriter {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            buf: String::with_capacity(cap),
        }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf.into_bytes()
    }

    #[inline]
    pub fn raw(&mut self, s: &str) {
        self.buf.push_str(s);
    }

    #[inline]
    pub fn ch(&mut self, c: char) {
        self.buf.push(c);
    }

    #[inline]
    pub fn str(&mut self, s: &str) {
        self.buf.push('"');
        for ch in s.chars() {
            match ch {
                '"' => self.buf.push_str("\\\""),
                '\\' => self.buf.push_str("\\\\"),
                '\n' => self.buf.push_str("\\n"),
                '\r' => self.buf.push_str("\\r"),
                '\t' => self.buf.push_str("\\t"),
                c if (c as u32) < 0x20 => {
                    let _ = write!(self.buf, "\\u{:04x}", c as u32);
                }
                c => self.buf.push(c),
            }
        }
        self.buf.push('"');
    }

    #[inline]
    pub fn key(&mut self, k: &str) {
        self.str(k);
        self.buf.push(':');
    }

    #[inline]
    pub fn comma(&mut self) {
        self.buf.push(',');
    }

    #[inline]
    pub fn bool(&mut self, v: bool) {
        self.buf.push_str(if v { "true" } else { "false" });
    }

    #[inline]
    pub fn u64(&mut self, v: u64) {
        let _ = write!(self.buf, "{v}");
    }

    #[inline]
    pub fn usize(&mut self, v: usize) {
        let _ = write!(self.buf, "{v}");
    }

    #[inline]
    pub fn u32(&mut self, v: u32) {
        let _ = write!(self.buf, "{v}");
    }

    #[inline]
    pub fn u8(&mut self, v: u8) {
        let _ = write!(self.buf, "{v}");
    }

    #[inline]
    pub fn hex_u64(&mut self, v: u64) {
        let _ = write!(self.buf, "\"{v:016x}\"");
    }

    #[inline]
    pub fn f64_2(&mut self, v: f64) {
        let clean = if v.is_finite() { v } else { 0.0 };
        let _ = write!(self.buf, "{clean:.2}");
    }

    #[inline]
    pub fn f64_4(&mut self, v: f64) {
        let clean = if v.is_finite() { v } else { 0.0 };
        let _ = write!(self.buf, "{clean:.4}");
    }

    #[inline]
    pub fn point(&mut self, p: Point) {
        self.ch('[');
        self.f64_2(p.x);
        self.comma();
        self.f64_2(p.y);
        self.ch(']');
    }

    #[inline]
    pub fn opt_u8(&mut self, v: Option<u8>) {
        match v {
            Some(x) => self.u8(x),
            None => self.raw("null"),
        }
    }

    #[inline]
    pub fn opt_usize(&mut self, v: Option<usize>) {
        match v {
            Some(x) => self.usize(x),
            None => self.raw("null"),
        }
    }

    #[inline]
    pub fn opt_u32(&mut self, v: Option<u32>) {
        match v {
            Some(x) => self.u32(x),
            None => self.raw("null"),
        }
    }

    pub fn write_room_config(&mut self, cfg: RoomConfig) {
        self.ch('{');
        self.key("max_tanks");
        self.u8(cfg.max_tanks);
        self.comma();
        self.key("arena_balanced");
        self.bool(cfg.arena_balanced);
        self.comma();
        self.key("friendly_fire");
        self.str(match cfg.friendly_fire {
            tank_core::FriendlyFirePolicy::Full => "full",
            tank_core::FriendlyFirePolicy::SelfOnly => "self_only",
            tank_core::FriendlyFirePolicy::Off => "off",
        });
        self.comma();
        self.key("delay_ticks");
        self.u8(cfg.delay_ticks);
        self.comma();
        self.key("fog_of_war_mode");
        self.bool(cfg.fog_of_war_mode);
        self.ch('}');
    }

    pub fn write_lobby_seat(&mut self, seat: &LobbySeat) {
        self.ch('{');
        self.key("slot");
        self.u8(seat.slot);
        self.comma();
        self.key("occupied");
        self.bool(seat.occupied);
        self.comma();
        self.key("role");
        self.str(seat_role_str(seat.role));
        self.comma();
        self.key("team");
        self.opt_u8(seat.team);
        self.comma();
        self.key("ready");
        self.bool(seat.ready);
        self.comma();
        self.key("name");
        self.str(&seat.name);
        self.ch('}');
    }

    pub fn write_team_ping(&mut self, ping: &TeamPing) {
        self.ch('{');
        self.key("sender");
        self.usize(ping.sender);
        self.comma();
        self.key("team");
        self.u8(ping.team);
        self.comma();
        self.key("tick");
        self.u64(ping.tick);
        self.comma();
        self.key("kind");
        self.str(ping.kind.as_str());
        self.comma();
        self.key("target");
        match ping.kind {
            TeamPingKind::Focus { target } => self.usize(target),
            _ => self.raw("null"),
        }
        self.comma();
        self.key("x");
        self.f64_2(ping.position.x);
        self.comma();
        self.key("y");
        self.f64_2(ping.position.y);
        self.ch('}');
    }
}

pub const fn seat_role_str(role: SeatRole) -> &'static str {
    match role {
        SeatRole::Human => "human",
        SeatRole::BotBridge => "bot_bridge",
        SeatRole::ServerLaika => "server_laika",
        SeatRole::Spectator => "spectator",
    }
}

pub const fn weapon_key(w: WeaponKind) -> &'static str {
    match w {
        WeaponKind::Bullet => "bullet",
        WeaponKind::Laser => "laser",
        WeaponKind::Frag => "frag",
        WeaponKind::Gatling => "gatling",
        WeaponKind::Homing => "homing",
        WeaponKind::RcMissile => "rc_missile",
        WeaponKind::DeathRay => "death_ray",
        WeaponKind::Mine => "mine",
    }
}

pub const fn equipment_key(eq: EquipmentKind) -> &'static str {
    match eq {
        EquipmentKind::ElToro => "el_toro",
        EquipmentKind::Shield => "shield",
        EquipmentKind::ElectroShield => "electro_shield",
    }
}

pub const fn projectile_key(k: ProjectileKind) -> &'static str {
    match k {
        ProjectileKind::FragBomb => "frag_bomb",
        ProjectileKind::Fragment => "fragment",
        ProjectileKind::Gatling => "gatling",
        ProjectileKind::Homing => "homing",
        ProjectileKind::RcMissile => "rc_missile",
    }
}

pub const fn phase_str(p: RoundPhase) -> (&'static str, u16) {
    match p {
        RoundPhase::Playing => ("playing", 0),
        RoundPhase::Aftermath { ticks_left } => ("aftermath", ticks_left),
        RoundPhase::Frozen { ticks_left } => ("frozen", ticks_left),
        RoundPhase::Reset { ticks_left } => ("reset", ticks_left),
    }
}

/// Serializes a viewer-filtered `RenderSnapshot` plus HUD/meta state into compact JSON.
#[allow(clippy::too_many_arguments)]
pub fn serialize_render_snapshot(
    snapshot: &RenderSnapshot,
    viewer: Option<TankId>,
    pings: &[TeamPing],
    scores: &[u64],
    teams: &[Option<u8>],
    names: &[String],
    checksum: u64,
) -> Vec<u8> {
    let visible = snapshot.visible_for(viewer);
    let mut w = JsonWriter::with_capacity(8192);
    let (phase_name, phase_ticks) = phase_str(visible.phase());
    let (grid_w, grid_h) = visible.dimensions();

    w.ch('{');
    w.key("tick");
    w.u64(visible.tick());
    w.comma();
    w.key("round");
    w.u64(visible.round_number());
    w.comma();
    w.key("phase");
    w.str(phase_name);
    w.comma();
    w.key("phase_ticks");
    w.u32(u32::from(phase_ticks));
    w.comma();
    w.key("viewer");
    w.opt_usize(viewer);
    w.comma();
    w.key("checksum");
    w.hex_u64(checksum);
    w.comma();
    w.key("width");
    w.u32(grid_w);
    w.comma();
    w.key("height");
    w.u32(grid_h);
    w.comma();
    w.key("scale");
    w.f64_4(visible.scale());
    w.comma();
    w.key("wall_thickness");
    w.f64_4(visible.wall_thickness());

    // Scores
    w.comma();
    w.key("scores");
    w.ch('[');
    for (i, &sc) in scores.iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.u64(sc);
    }
    w.ch(']');

    // Teams
    w.comma();
    w.key("teams");
    w.ch('[');
    for (i, &tm) in teams.iter().take(scores.len()).enumerate() {
        if i > 0 {
            w.comma();
        }
        w.opt_u8(tm);
    }
    w.ch(']');

    // Names
    w.comma();
    w.key("names");
    w.ch('[');
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.str(name);
    }
    w.ch(']');

    // Walls: flat array of [x1, y1, x2, y2]
    w.comma();
    w.key("walls");
    w.ch('[');
    for (i, seg) in visible.wall_segments().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        let s = seg.start();
        let e = seg.end();
        w.ch('[');
        w.f64_2(s.x);
        w.comma();
        w.f64_2(s.y);
        w.comma();
        w.f64_2(e.x);
        w.comma();
        w.f64_2(e.y);
        w.ch(']');
    }
    w.ch(']');

    // Tanks
    w.comma();
    w.key("tanks");
    w.ch('[');
    for (i, t) in visible.tanks().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.ch('{');
        w.key("id");
        w.usize(t.id);
        w.comma();
        w.key("team");
        w.opt_u8(t.team);
        w.comma();
        w.key("x");
        w.f64_2(t.pose.position.x);
        w.comma();
        w.key("y");
        w.f64_2(t.pose.position.y);
        w.comma();
        w.key("angle");
        w.f64_2(t.pose.angle_deg);
        w.comma();
        w.key("alive");
        w.bool(t.alive);
        w.comma();
        w.key("score");
        w.u64(t.score);
        w.comma();
        w.key("live_bullets");
        w.usize(t.live_bullets);
        w.comma();
        w.key("weapon");
        w.str(weapon_key(t.weapon));
        w.comma();
        w.key("mines_left");
        w.u32(t.mines_left);
        w.comma();
        w.key("lives");
        w.u8(t.lives);
        w.comma();
        w.key("invuln_ticks");
        w.u32(u32::from(t.invuln_ticks));
        w.comma();
        w.key("respawn_delay");
        w.u32(u32::from(t.respawn_delay));
        w.comma();
        w.key("locked");
        w.bool(t.control_locked);
        w.comma();
        w.key("tank_scale");
        w.f64_4(t.tank_scale);
        w.ch('}');
    }
    w.ch(']');

    // Bullets
    w.comma();
    w.key("bullets");
    w.ch('[');
    for (i, b) in visible.bullets().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.ch('{');
        w.key("owner");
        w.usize(b.owner);
        w.comma();
        w.key("x");
        w.f64_2(b.position.x);
        w.comma();
        w.key("y");
        w.f64_2(b.position.y);
        w.comma();
        w.key("vx");
        w.f64_2(b.velocity.x);
        w.comma();
        w.key("vy");
        w.f64_2(b.velocity.y);
        w.ch('}');
    }
    w.ch(']');

    // Crates
    w.comma();
    w.key("crates");
    w.ch('[');
    for (i, c) in visible.crates().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        let weapon = visible.crate_weapon(i).unwrap_or(WeaponKind::Bullet);
        w.ch('{');
        w.key("x");
        w.f64_2(c.position.x);
        w.comma();
        w.key("y");
        w.f64_2(c.position.y);
        w.comma();
        w.key("angle");
        w.f64_2(c.angle_deg);
        w.comma();
        w.key("scale");
        w.f64_4(c.scale);
        w.comma();
        w.key("landed");
        w.bool(c.landed);
        w.comma();
        w.key("weapon");
        w.str(weapon_key(weapon));
        w.ch('}');
    }
    w.ch(']');

    // Projectiles
    w.comma();
    w.key("projectiles");
    w.ch('[');
    for (i, p) in visible.projectiles().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.ch('{');
        w.key("kind");
        w.str(projectile_key(p.kind));
        w.comma();
        w.key("owner");
        w.usize(p.owner);
        w.comma();
        w.key("x");
        w.f64_2(p.position.x);
        w.comma();
        w.key("y");
        w.f64_2(p.position.y);
        w.comma();
        w.key("angle");
        w.f64_2(p.angle_deg);
        w.comma();
        w.key("opacity");
        w.f64_4(p.opacity);
        w.comma();
        w.key("homing_active");
        w.bool(p.homing_active);
        w.comma();
        w.key("homing_target");
        w.opt_usize(p.homing_target);
        w.ch('}');
    }
    w.ch(']');

    // Lasers
    w.comma();
    w.key("lasers");
    w.ch('[');
    for (i, l) in visible.lasers().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.ch('{');
        w.key("owner");
        w.usize(l.owner);
        w.comma();
        w.key("points");
        w.ch('[');
        for (j, &pt) in l.points.iter().enumerate() {
            if j > 0 {
                w.comma();
            }
            w.point(pt);
        }
        w.ch(']');
        w.ch('}');
    }
    w.ch(']');

    // Aimers
    w.comma();
    w.key("aimers");
    w.ch('[');
    for (i, a) in visible.aimers().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.ch('{');
        w.key("owner");
        w.usize(a.owner);
        w.comma();
        w.key("reflection");
        w.opt_usize(a.reflection);
        w.comma();
        w.key("points");
        w.ch('[');
        for (j, &pt) in a.points.iter().enumerate() {
            if j > 0 {
                w.comma();
            }
            w.point(pt);
        }
        w.ch(']');
        w.ch('}');
    }
    w.ch(']');

    // Remote signals
    w.comma();
    w.key("remote_signals");
    w.ch('[');
    for (i, s) in visible.remote_signals().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.ch('{');
        w.key("owner");
        w.usize(s.owner);
        w.comma();
        w.key("source");
        w.point(s.source);
        w.comma();
        w.key("target");
        w.point(s.target);
        w.comma();
        w.key("phase");
        w.f64_4(s.phase);
        w.comma();
        w.key("diameter");
        w.f64_2(s.diameter);
        w.ch('}');
    }
    w.ch(']');

    // Death rays
    w.comma();
    w.key("death_rays");
    w.ch('[');
    for (i, d) in visible.death_rays().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.ch('{');
        w.key("owner");
        w.usize(d.owner);
        w.comma();
        w.key("origin");
        w.point(d.origin);
        w.comma();
        w.key("warmup_left");
        w.u32(d.warmup_left);
        w.comma();
        w.key("active_left");
        w.u32(d.active_left);
        w.comma();
        w.key("charge_radius");
        w.f64_2(d.charge_radius);
        w.comma();
        w.key("thickness");
        w.f64_2(d.thickness);
        w.comma();
        w.key("points");
        w.ch('[');
        for (j, &pt) in d.points.iter().enumerate() {
            if j > 0 {
                w.comma();
            }
            w.point(pt);
        }
        w.ch(']');
        w.ch('}');
    }
    w.ch(']');

    // Visible mines (already filtered by visible_for)
    w.comma();
    w.key("mines");
    w.ch('[');
    for (i, m) in visible.mines().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.ch('{');
        w.key("owner");
        w.usize(m.owner);
        w.comma();
        w.key("x");
        w.f64_2(m.position.x);
        w.comma();
        w.key("y");
        w.f64_2(m.position.y);
        w.comma();
        w.key("angle");
        w.f64_2(m.angle_deg);
        w.comma();
        w.key("settled");
        w.bool(m.settled);
        w.comma();
        w.key("opacity");
        w.f64_4(m.opacity);
        w.comma();
        w.key("armed");
        w.bool(m.armed);
        w.comma();
        w.key("detonation_left");
        w.opt_u32(m.detonation_left);
        w.comma();
        w.key("trigger_radius");
        w.f64_2(m.trigger_radius);
        w.ch('}');
    }
    w.ch(']');

    // Equipment
    w.comma();
    w.key("equipment");
    w.ch('[');
    for (i, eq) in visible.equipment().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.ch('{');
        match *eq {
            EquipmentSnapshot::Shield {
                owner,
                center,
                radius,
                impacts_left,
                wave_phase,
                ..
            } => {
                w.key("kind");
                w.str("shield");
                w.comma();
                w.key("owner");
                w.usize(owner);
                w.comma();
                w.key("x");
                w.f64_2(center.x);
                w.comma();
                w.key("y");
                w.f64_2(center.y);
                w.comma();
                w.key("radius");
                w.f64_2(radius);
                w.comma();
                w.key("impacts_left");
                w.usize(impacts_left);
                w.comma();
                w.key("wave_phase");
                w.u32(wave_phase);
            }
            EquipmentSnapshot::ElToro {
                owner,
                phase,
                horns,
                radius,
                impacts_left,
            } => {
                w.key("kind");
                w.str("el_toro");
                w.comma();
                w.key("owner");
                w.usize(owner);
                w.comma();
                w.key("phase");
                w.str(match phase {
                    ToroPhase::Ready => "ready",
                    ToroPhase::Charging { .. } => "charging",
                    ToroPhase::Running { .. } => "running",
                });
                w.comma();
                w.key("horns");
                w.ch('[');
                w.point(horns[0]);
                w.comma();
                w.point(horns[1]);
                w.ch(']');
                w.comma();
                w.key("radius");
                w.f64_2(radius);
                w.comma();
                w.key("impacts_left");
                w.u32(impacts_left);
            }
            EquipmentSnapshot::ElectroShield {
                owner,
                center,
                radius,
                charges_left,
                ticks_left,
                pulse_phase,
            } => {
                w.key("kind");
                w.str("electro_shield");
                w.comma();
                w.key("owner");
                w.usize(owner);
                w.comma();
                w.key("x");
                w.f64_2(center.x);
                w.comma();
                w.key("y");
                w.f64_2(center.y);
                w.comma();
                w.key("radius");
                w.f64_2(radius);
                w.comma();
                w.key("charges_left");
                w.u32(u32::from(charges_left));
                w.comma();
                w.key("ticks_left");
                w.u32(ticks_left);
                w.comma();
                w.key("pulse_phase");
                w.u32(pulse_phase);
            }
        }
        w.ch('}');
    }
    w.ch(']');

    // Toro trails
    w.comma();
    w.key("toro_trails");
    w.ch('[');
    for (i, tr) in visible.toro_trails().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.ch('{');
        w.key("owner");
        w.usize(tr.owner);
        w.comma();
        w.key("age");
        w.u32(tr.age);
        w.comma();
        w.key("corners");
        w.ch('[');
        for (j, &c) in tr.corners.iter().enumerate() {
            if j > 0 {
                w.comma();
            }
            w.point(c);
        }
        w.ch(']');
        w.ch('}');
    }
    w.ch(']');

    // Active Team Pings
    w.comma();
    w.key("pings");
    w.ch('[');
    for (i, p) in pings.iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        w.write_team_ping(p);
    }
    w.ch(']');

    // Airdrops (telegraphing & landed high-value crates)
    w.comma();
    w.key("airdrops");
    w.ch('[');
    for (i, d) in visible.airdrops().iter().enumerate() {
        if i > 0 {
            w.comma();
        }
        let (reward_kind, reward_name) = match d.reward {
            AirdropReward::Weapon(wk) => ("weapon", weapon_key(wk)),
            AirdropReward::Equipment(eq) => ("equipment", equipment_key(eq)),
        };
        w.ch('{');
        w.key("x");
        w.f64_2(d.position.x);
        w.comma();
        w.key("y");
        w.f64_2(d.position.y);
        w.comma();
        w.key("ticks_left");
        w.u32(d.ticks_left);
        w.comma();
        w.key("total_ticks");
        w.u32(d.total_ticks);
        w.comma();
        w.key("reward_kind");
        w.str(reward_kind);
        w.comma();
        w.key("reward_name");
        w.str(reward_name);
        w.ch('}');
    }
    w.ch(']');

    // StormZone (shrinking poison ring)
    w.comma();
    w.key("storm");
    match visible.storm() {
        Some(s) => {
            w.ch('{');
            w.key("x");
            w.f64_2(s.center.x);
            w.comma();
            w.key("y");
            w.f64_2(s.center.y);
            w.comma();
            w.key("radius");
            w.f64_2(s.radius);
            w.comma();
            w.key("max_radius");
            w.f64_2(s.max_radius);
            w.comma();
            w.key("active");
            w.bool(s.active);
            w.comma();
            w.key("ticks_until_start");
            w.u32(s.ticks_until_start);
            w.ch('}');
        }
        None => w.raw("null"),
    }

    w.ch('}');
    w.into_bytes()
}
