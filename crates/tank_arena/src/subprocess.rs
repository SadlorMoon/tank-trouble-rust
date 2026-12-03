//! 外部离线战斗程序子进程运行器：Stdio JSON-Line 协议 + 单步硬超时 + 可选公平观测延迟队列。

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use tank_core::{RenderSnapshot, TankId, TankInput};

use crate::protocol::{encode_round_start, encode_tick_observation, parse_action_line};

pub struct SubprocessBot {
    name: String,
    slot: TankId,
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
    timeout: Duration,
    delay_ticks: usize,
    obs_queue: VecDeque<String>,
    last_input: TankInput,
    last_round: u64,
    pub timeouts: u64,
}

impl SubprocessBot {
    pub fn spawn(
        name: impl Into<String>,
        slot: TankId,
        command_line: &str,
        timeout_ms: u64,
        delay_ticks: usize,
    ) -> Result<Self, String> {
        let parts: Vec<&str> = command_line.split_whitespace().collect();
        let (program, args) = parts
            .split_first()
            .ok_or_else(|| "外部 Bot 启动命令不能为空".to_string())?;
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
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
            timeout: Duration::from_millis(timeout_ms.max(1)),
            delay_ticks,
            obs_queue: VecDeque::new(),
            last_input: TankInput::default(),
            last_round: 0,
            timeouts: 0,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn decide(&mut self, snapshot: &RenderSnapshot) -> TankInput {
        if snapshot.round_number() != self.last_round {
            self.last_round = snapshot.round_number();
            self.obs_queue.clear();
            self.last_input = TankInput::default();
            let header = encode_round_start(snapshot, self.slot);
            let _ = writeln!(self.stdin, "{header}");
            let _ = self.stdin.flush();
        }
        let obs = encode_tick_observation(snapshot, self.slot);
        self.obs_queue.push_back(obs);
        if self.obs_queue.len() <= self.delay_ticks {
            return TankInput::default();
        }
        let payload = self.obs_queue.pop_front().unwrap_or_default();
        if writeln!(self.stdin, "{payload}").is_err() || self.stdin.flush().is_err() {
            return TankInput::default();
        }
        match self.rx.recv_timeout(self.timeout) {
            Ok(line) => {
                let input = parse_action_line(&line);
                self.last_input = input;
                input
            }
            Err(_) => {
                self.timeouts += 1;
                self.last_input
            }
        }
    }
}

impl Drop for SubprocessBot {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
