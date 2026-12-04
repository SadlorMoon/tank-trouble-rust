//! 外部离线战斗程序子进程运行器：Stdio JSON-Line 协议 + 全席位共享帧截止时间 + tick 防串帧 + stderr 诊断捕获 + 公平观测延迟队列。

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tank_core::{RenderSnapshot, TankId, TankInput, TeamPing};

use crate::protocol::{
    encode_round_end, encode_round_start_with_meta, parse_action_full, ParsedPing,
    PreparedTickObservation, RoundStartMeta,
};

const STDERR_TAIL_LIMIT: usize = 20;

pub struct SubprocessBot {
    name: String,
    slot: TankId,
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    timeout: Duration,
    delay_ticks: usize,
    obs_queue: VecDeque<(u64, String)>,
    scratch_obs: String,
    last_round: u64,
    last_sent_round_tick: Option<(u64, u64)>,
    last_action: TankInput,
    last_ping: Option<ParsedPing>,
    last_thought: Option<String>,
    replied_once: bool,
    steady_latencies_us: Vec<u32>,
    pub timeouts: u64,
    pub stale_replies: u64,
}

/// 兼容 Windows `CommandLineToArgvW` 语义的命令行分词器：
/// 仅以双引号 `"` 作为含空格参数的定界符，保留 Windows 路径反斜杠与字面量单引号（如 `python -c exec(__import__('base64')...)`）。
pub(crate) fn split_command_line(command_line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut in_double_quote = false;
    let mut chars = command_line.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_double_quote {
            if ch == '"' {
                in_double_quote = false;
            } else if ch == '\\' && chars.peek() == Some(&'"') {
                cur.push('"');
                chars.next();
            } else {
                cur.push(ch);
            }
        } else if ch == '"' {
            in_double_quote = true;
            in_token = true;
        } else if ch.is_whitespace() {
            if in_token {
                args.push(std::mem::take(&mut cur));
                in_token = false;
            }
        } else {
            cur.push(ch);
            in_token = true;
        }
    }
    if in_token {
        args.push(cur);
    }
    args
}

impl SubprocessBot {
    pub fn spawn(
        name: impl Into<String>,
        slot: TankId,
        command_line: &str,
        timeout_ms: u64,
        delay_ticks: usize,
    ) -> Result<Self, String> {
        let parts = split_command_line(command_line);
        let (program, args) = parts
            .split_first()
            .ok_or_else(|| "外部 Bot 启动命令不能为空".to_string())?;
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("无法启动外部 Bot `{command_line}`: {e}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "无法获取子进程 stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "无法获取子进程 stdout".to_string())?;
        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_TAIL_LIMIT)));
        if let Some(stderr) = child.stderr.take() {
            let tail_ref = Arc::clone(&stderr_tail);
            thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Ok(mut buf) = tail_ref.lock() {
                        if buf.len() >= STDERR_TAIL_LIMIT {
                            buf.pop_front();
                        }
                        buf.push_back(trimmed.to_string());
                    }
                }
            });
        }
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            name: name.into(),
            slot,
            child,
            stdin,
            rx,
            stderr_tail,
            timeout: Duration::from_millis(timeout_ms.max(1)),
            delay_ticks,
            obs_queue: VecDeque::new(),
            scratch_obs: String::with_capacity(2048),
            last_round: 0,
            last_sent_round_tick: None,
            last_action: TankInput::default(),
            last_ping: None,
            last_thought: None,
            replied_once: false,
            steady_latencies_us: Vec::with_capacity(512),
            timeouts: 0,
            stale_replies: 0,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// 返回子进程最近捕获的若干行 stderr 报错信息（便于黑盒 Bot 调试）。
    pub fn stderr_tail(&self) -> Vec<String> {
        self.stderr_tail
            .lock()
            .map(|buf| buf.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// 若子进程在对局结束前已提前退出/崩溃，返回其退出码。
    pub fn exited_early(&mut self) -> Option<i32> {
        self.child
            .try_wait()
            .ok()
            .flatten()
            .map(|status| status.code().unwrap_or(-1))
    }

    /// 返回稳态响应耗时统计 `(avg_ms, p95_ms, max_ms)`（剔除进程冷启动首帧）。
    pub fn latency_summary_ms(&self) -> Option<(f64, f64, f64)> {
        if self.steady_latencies_us.is_empty() {
            return None;
        }
        let mut sorted = self.steady_latencies_us.clone();
        sorted.sort_unstable();
        let sum: u64 = sorted.iter().map(|&v| u64::from(v)).sum();
        let avg = (sum as f64 / sorted.len() as f64) / 1000.0;
        let p95_idx = ((sorted.len() as f64 * 0.95).ceil() as usize)
            .saturating_sub(1)
            .min(sorted.len() - 1);
        let p95 = f64::from(sorted[p95_idx]) / 1000.0;
        let max = f64::from(*sorted.last().unwrap_or(&0)) / 1000.0;
        Some((avg, p95, max))
    }

    /// 阶段 1：向子进程异步写入本帧观测（不阻塞等待），返回本次实际下发的观测 tick。
    pub fn send_observation(&mut self, snapshot: &RenderSnapshot) -> Option<u64> {
        let prepared = PreparedTickObservation::from_snapshot(snapshot);
        self.send_prepared_observation(snapshot, &prepared)
    }

    /// 复用本帧预序列化公共段落，向子进程异步写入本帧观测（不含队内信号）。
    pub fn send_prepared_observation(
        &mut self,
        snapshot: &RenderSnapshot,
        prepared: &PreparedTickObservation,
    ) -> Option<u64> {
        self.send_prepared_observation_with_pings(snapshot, prepared, &[])
    }

    /// 复用本帧预序列化公共段落并附带按队隔离的 `team_pings`，向子进程异步写入本帧观测。
    ///
    /// 内置严格单调 `(round, tick)` 守卫：即使未来接入带 Rollback 的远程联机桥接层，
    /// 外部无状态 Bot 也绝不会收到回滚倒退或重复的同一 tick。
    pub fn send_prepared_observation_with_pings(
        &mut self,
        snapshot: &RenderSnapshot,
        prepared: &PreparedTickObservation,
        team_pings: &[TeamPing],
    ) -> Option<u64> {
        let round = snapshot.round_number();
        let tick = snapshot.tick();
        if let Some((prev_round, prev_tick)) = self.last_sent_round_tick {
            if round == prev_round && tick <= prev_tick {
                return None;
            }
        }
        if round != self.last_round {
            if self.last_round > 0 {
                let scores: Vec<u64> = snapshot.tanks().iter().map(|t| t.score).collect();
                let end_msg = encode_round_end(self.last_round, tick, &scores);
                let _ = writeln!(self.stdin, "{end_msg}");
            }
            self.last_round = round;
            self.last_sent_round_tick = None;
            self.last_action = TankInput::default();
            self.last_ping = None;
            self.last_thought = None;
            self.obs_queue.clear();
            // 清空上一回合遗留在通道里的迟到回复
            while self.rx.try_recv().is_ok() {}
            let header = encode_round_start_with_meta(
                snapshot,
                self.slot,
                RoundStartMeta {
                    delay_ticks: self.delay_ticks,
                    timeout_ms: self.timeout.as_millis() as u64,
                    ..RoundStartMeta::default()
                },
            );
            let _ = writeln!(self.stdin, "{header}");
            let _ = self.stdin.flush();
        }
        self.last_sent_round_tick = Some((round, tick));
        if self.delay_ticks == 0 {
            prepared.encode_into_with_pings(snapshot, self.slot, team_pings, &mut self.scratch_obs);
            if writeln!(self.stdin, "{}", self.scratch_obs).is_err() || self.stdin.flush().is_err()
            {
                return None;
            }
            return Some(tick);
        }
        let obs = prepared.encode_for_with_pings(snapshot, self.slot, team_pings);
        self.obs_queue.push_back((tick, obs));
        if self.obs_queue.len() <= self.delay_ticks {
            return None;
        }
        let (sent_tick, payload) = self.obs_queue.pop_front()?;
        if writeln!(self.stdin, "{payload}").is_err() || self.stdin.flush().is_err() {
            return None;
        }
        Some(sent_tick)
    }

    /// 阶段 2：在共享帧截止时间前等待回复；若回复携带过期 tick 则丢弃，超时按公开规则降级为空操作。
    pub fn recv_action_until(
        &mut self,
        sent_at: Instant,
        deadline: Instant,
        expected_tick: u64,
    ) -> TankInput {
        self.last_ping = None;
        self.last_thought = None;
        loop {
            let now = Instant::now();
            let Some(remaining) = deadline.checked_duration_since(now) else {
                self.timeouts += 1;
                self.last_action = TankInput::default();
                return TankInput::default();
            };
            match self.rx.recv_timeout(remaining) {
                Ok(line) => {
                    let (reply_tick, input, parsed_ping, parsed_thought) =
                        parse_action_full(&line);
                    if let Some(t) = reply_tick {
                        if t < expected_tick {
                            // 丢弃上一帧迟到的过期回复，继续等本帧回复
                            self.stale_replies += 1;
                            continue;
                        }
                    }
                    let elapsed_us = sent_at.elapsed().as_micros().min(u128::from(u32::MAX)) as u32;
                    if self.replied_once {
                        self.steady_latencies_us.push(elapsed_us);
                    } else {
                        self.replied_once = true;
                    }
                    self.last_action = input;
                    self.last_ping = parsed_ping;
                    self.last_thought = parsed_thought;
                    return input;
                }
                Err(_) => {
                    self.timeouts += 1;
                    self.last_action = TankInput::default();
                    return TankInput::default();
                }
            }
        }
    }

    /// 返回最近一次有效动作（用于联机回滚跳过重复观测帧时复用）。
    pub fn last_action(&self) -> TankInput {
        self.last_action
    }

    /// 取出本帧外部 Bot 附带的标准队内战术信号（仅当所属席位属于某队伍时有效）。
    pub fn take_pending_ping(&mut self, snapshot: &RenderSnapshot) -> Option<TeamPing> {
        let parsed = self.last_ping.take()?;
        let team = snapshot.tanks().get(self.slot).and_then(|t| t.team)?;
        Some(TeamPing {
            sender: self.slot,
            team,
            tick: snapshot.tick(),
            kind: parsed.kind,
            position: parsed.position,
        })
    }

    /// 取出本帧外部 Bot 附带的简短思考弹幕（AI CoT Danmaku，已截断清洗至 <=120 UTF-8 字符）。
    pub fn take_pending_thought(&mut self) -> Option<String> {
        self.last_thought.take()
    }

    pub fn decide(&mut self, snapshot: &RenderSnapshot) -> TankInput {
        let Some(sent_tick) = self.send_observation(snapshot) else {
            return TankInput::default();
        };
        let sent_at = Instant::now();
        let deadline = sent_at + self.timeout;
        self.recv_action_until(sent_at, deadline, sent_tick)
    }
}

/// 并行向所有外部 Bot 下发本帧观测，并在同一个共享帧截止时间（`timeout_ms`）内统一回收动作。
pub fn decide_batch(
    bots: &mut [Option<SubprocessBot>],
    snapshot: &RenderSnapshot,
    timeout_ms: u64,
) -> Vec<Option<TankInput>> {
    decide_batch_with_pings(bots, snapshot, timeout_ms, &[])
}

/// 带队内标准战术信号的批量外部 Bot 决策。
pub fn decide_batch_with_pings(
    bots: &mut [Option<SubprocessBot>],
    snapshot: &RenderSnapshot,
    timeout_ms: u64,
    team_pings: &[TeamPing],
) -> Vec<Option<TankInput>> {
    if !bots.iter().any(Option::is_some) {
        return vec![None; bots.len()];
    }
    let prepared = PreparedTickObservation::from_snapshot(snapshot);
    let mut pending: Vec<Option<u64>> = Vec::with_capacity(bots.len());
    for bot in bots.iter_mut() {
        pending.push(
            bot.as_mut()
                .and_then(|b| b.send_prepared_observation_with_pings(snapshot, &prepared, team_pings)),
        );
    }
    let sent_at = Instant::now();
    let deadline = sent_at + Duration::from_millis(timeout_ms.max(1));
    let mut results = vec![None; bots.len()];
    for ((bot, sent), out) in bots
        .iter_mut()
        .zip(pending)
        .zip(results.iter_mut())
    {
        if let Some(b) = bot.as_mut() {
            *out = Some(match sent {
                Some(sent_tick) => b.recv_action_until(sent_at, deadline, sent_tick),
                None => TankInput::default(),
            });
        }
    }
    results
}

impl Drop for SubprocessBot {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::split_command_line;

    #[test]
    fn split_command_line_handles_windows_paths_and_quotes() {
        let parts = split_command_line(
            r#"python "C:\My Bots\neural_policy_bot.py" --weights "C:\Users\Admin\AppData\Local\Temp\trained.json" --hybrid-safety"#,
        );
        assert_eq!(
            parts,
            vec![
                "python",
                r"C:\My Bots\neural_policy_bot.py",
                "--weights",
                r"C:\Users\Admin\AppData\Local\Temp\trained.json",
                "--hybrid-safety",
            ]
        );
        let inline = split_command_line(
            "python -u -c exec(__import__('base64').b64decode('YWJj').decode())",
        );
        assert_eq!(
            inline,
            vec![
                "python",
                "-u",
                "-c",
                "exec(__import__('base64').b64decode('YWJj').decode())",
            ]
        );
    }
}
