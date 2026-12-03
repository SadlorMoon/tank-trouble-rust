//! 高效双轨对局存储：
//! 1. `.ttrep` 确定性输入回放（每 tick 每车仅 1 字节位掩码，16 车 60 秒约 24 KB）；
//! 2. `.telemetry.json` AI 复盘摘要（击杀/自杀/阵亡前快照，供 AI 自我改进代码）。

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use tank_core::{Hit, MazeOptions, RenderSnapshot, TankId, TankInput};

pub fn encode_input_byte(input: TankInput) -> u8 {
    u8::from(input.forward)
        | (u8::from(input.backward) << 1)
        | (u8::from(input.left) << 2)
        | (u8::from(input.right) << 3)
        | (u8::from(input.fire) << 4)
}

pub fn decode_input_byte(byte: u8) -> TankInput {
    TankInput {
        forward: (byte & 1) != 0,
        backward: (byte & 2) != 0,
        left: (byte & 4) != 0,
        right: (byte & 8) != 0,
        fire: (byte & 16) != 0,
    }
}

/// 紧凑确定性回放记录。
#[derive(Clone, Debug)]
pub struct ArenaReplay {
    pub seed: u64,
    pub tank_count: usize,
    pub maze: MazeOptions,
    pub bot_names: Vec<String>,
    pub frames: Vec<u8>,
}

impl ArenaReplay {
    pub fn new(seed: u64, tank_count: usize, maze: MazeOptions, bot_names: Vec<String>) -> Self {
        Self {
            seed,
            tank_count,
            maze,
            bot_names,
            frames: Vec::new(),
        }
    }

    pub fn push_tick(&mut self, inputs: &[TankInput]) {
        for &inp in inputs {
            self.frames.push(encode_input_byte(inp));
        }
    }

    pub fn tick_count(&self) -> usize {
        self.frames.len().checked_div(self.tank_count).unwrap_or(0)
    }

    pub fn tick_inputs(&self, tick: usize) -> Option<Vec<TankInput>> {
        let start = tick.checked_mul(self.tank_count)?;
        let end = start.checked_add(self.tank_count)?;
        let slice = self.frames.get(start..end)?;
        Some(slice.iter().copied().map(decode_input_byte).collect())
    }

    /// 保存为极简 `.ttrep` 文件（文本 Header + Hex 输入流）。
    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        let mut out = String::with_capacity(256 + self.frames.len() * 2);
        let _ = writeln!(out, "TTREP_V1");
        let _ = writeln!(out, "seed={}", self.seed);
        let _ = writeln!(out, "tanks={}", self.tank_count);
        let _ = writeln!(
            out,
            "maze={}x{}:{}",
            self.maze.width,
            self.maze.height,
            u8::from(self.maze.open_dead_ends)
        );
        let _ = writeln!(out, "bots={}", self.bot_names.join(","));
        out.push_str("hex=");
        for &b in &self.frames {
            let _ = write!(out, "{b:02x}");
        }
        out.push('\n');
        fs::write(path, out).map_err(|e| format!("写入回放失败: {e}"))
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("读取回放失败: {e}"))?;
        let mut seed = 0u64;
        let mut tank_count = 2usize;
        let mut maze = MazeOptions::for_arena(2);
        let mut bot_names = Vec::new();
        let mut frames = Vec::new();
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("seed=") {
                seed = v.parse().map_err(|_| "无效 seed".to_string())?;
            } else if let Some(v) = line.strip_prefix("tanks=") {
                tank_count = v.parse().map_err(|_| "无效 tanks".to_string())?;
            } else if let Some(v) = line.strip_prefix("maze=") {
                let mut parts = v.split(':');
                let dims = parts.next().unwrap_or("10x8");
                let mut wh = dims.split('x');
                let w: u32 = wh.next().and_then(|x| x.parse().ok()).unwrap_or(10);
                let h: u32 = wh.next().and_then(|x| x.parse().ok()).unwrap_or(8);
                let open = parts.next() == Some("1");
                maze = MazeOptions {
                    width: w,
                    height: h,
                    open_dead_ends: open,
                };
            } else if let Some(v) = line.strip_prefix("bots=") {
                bot_names = v.split(',').map(str::to_string).collect();
            } else if let Some(hex) = line.strip_prefix("hex=") {
                let bytes = hex.as_bytes();
                frames.reserve(bytes.len() / 2);
                for pair in bytes.as_chunks::<2>().0 {
                    let s = std::str::from_utf8(pair).map_err(|_| "无效 hex".to_string())?;
                    let b = u8::from_str_radix(s, 16).map_err(|_| "无效 hex 字节".to_string())?;
                    frames.push(b);
                }
            }
        }
        Ok(Self {
            seed,
            tank_count,
            maze,
            bot_names,
            frames,
        })
    }
}

#[derive(Clone, Debug)]
pub struct KillRecord {
    pub tick: u64,
    pub round: u64,
    pub killer: TankId,
    pub victim: TankId,
    pub suicide: bool,
    pub pre_death_bullets: usize,
    pub victim_pos: [f64; 2],
}

/// 供 AI 自我改进的对局复盘遥测。
pub struct MatchTelemetry {
    pub bot_names: Vec<String>,
    pub kills: Vec<u64>,
    pub deaths: Vec<u64>,
    pub suicides: Vec<u64>,
    pub alive_ticks: Vec<u64>,
    pub events: Vec<KillRecord>,
    recent_bullet_counts: VecDeque<usize>,
}

impl MatchTelemetry {
    pub fn new(bot_names: Vec<String>) -> Self {
        let n = bot_names.len();
        Self {
            bot_names,
            kills: vec![0; n],
            deaths: vec![0; n],
            suicides: vec![0; n],
            alive_ticks: vec![0; n],
            events: Vec::new(),
            recent_bullet_counts: VecDeque::with_capacity(64),
        }
    }

    pub fn observe(&mut self, snapshot: &RenderSnapshot, hits: &[Hit]) {
        for t in snapshot.tanks() {
            if t.alive {
                self.alive_ticks[t.id] += 1;
            }
        }
        let proj_count = snapshot.bullets().len() + snapshot.projectiles().len();
        if self.recent_bullet_counts.len() >= 50 {
            self.recent_bullet_counts.pop_front();
        }
        self.recent_bullet_counts.push_back(proj_count);
        for &h in hits {
            self.deaths[h.victim] += 1;
            let suicide = h.owner == h.victim;
            if suicide {
                self.suicides[h.owner] += 1;
            } else {
                self.kills[h.owner] += 1;
            }
            let pos = snapshot.tanks()[h.victim].pose.position;
            self.events.push(KillRecord {
                tick: snapshot.tick(),
                round: snapshot.round_number(),
                killer: h.owner,
                victim: h.victim,
                suicide,
                pre_death_bullets: proj_count,
                victim_pos: [pos.x, pos.y],
            });
        }
    }

    pub fn to_json(&self, scores: &[u64]) -> String {
        let mut s = String::with_capacity(2048);
        s.push_str("{\"bots\":[");
        for i in 0..self.bot_names.len() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"slot\":{},\"name\":\"{}\",\"score\":{},\"kills\":{},\"deaths\":{},\"suicides\":{},\"alive_ticks\":{}}}",
                i,
                self.bot_names[i],
                scores.get(i).copied().unwrap_or(0),
                self.kills[i],
                self.deaths[i],
                self.suicides[i],
                self.alive_ticks[i]
            );
        }
        s.push_str("],\"events\":[");
        for (i, ev) in self.events.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"tick\":{},\"round\":{},\"killer\":{},\"victim\":{},\"suicide\":{},\"projectiles_on_field\":{},\"victim_pos\":[{:.1},{:.1}]}}",
                ev.tick,
                ev.round,
                ev.killer,
                ev.victim,
                ev.suicide,
                ev.pre_death_bullets,
                ev.victim_pos[0],
                ev.victim_pos[1]
            );
        }
        s.push_str("]}\n");
        s
    }

    pub fn save_json(&self, path: &Path, scores: &[u64]) -> Result<(), String> {
        fs::write(path, self.to_json(scores)).map_err(|e| format!("写入遥测失败: {e}"))
    }
}
