//! Windows-safe non-blocking JSON-Lines subprocess bot runner.

use std::io::{BufRead, BufReader, BufWriter, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use tank_core::TankInput;

use crate::protocol::{BotAction, EndMessage, TickObservation};

/// Splits a command line using Windows `CommandLineToArgvW`-compatible double-quote rules.
///
/// - Splits on ASCII whitespace (`' '`, `'\t'`, `'\r'`, `'\n'`) outside double quotes `"`.
/// - Strips outer `"` quotes and handles backslash escapes immediately preceding `"`:
///   - `2n` backslashes followed by `"` emits `n` backslashes and toggles quote mode.
///   - `2n + 1` backslashes followed by `"` emits `n` backslashes and a literal `"`.
///   - Backslashes NOT immediately followed by `"` are preserved literally (safe for Windows paths).
/// - NEVER strips single quotes `'`, preserving Python one-liners like `python -c "print('hi')"`
///   and `python -c print('hi')`.
pub fn split_command_args(cmd: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut in_token = false;
    let mut chars = cmd.chars().peekable();

    while let Some(ch) = chars.next() {
        if !in_quotes && ch.is_ascii_whitespace() {
            if in_token {
                args.push(std::mem::take(&mut current));
                in_token = false;
            }
            continue;
        }

        in_token = true;

        if ch == '\\' {
            let mut backslashes = 1usize;
            while matches!(chars.peek(), Some('\\')) {
                chars.next();
                backslashes += 1;
            }
            if matches!(chars.peek(), Some('"')) {
                chars.next();
                for _ in 0..(backslashes / 2) {
                    current.push('\\');
                }
                if backslashes % 2 == 1 {
                    current.push('"');
                } else {
                    in_quotes = !in_quotes;
                }
            } else {
                for _ in 0..backslashes {
                    current.push('\\');
                }
            }
        } else if ch == '"' {
            in_quotes = !in_quotes;
        } else {
            current.push(ch);
        }
    }

    if in_token {
        args.push(current);
    }

    args
}

/// Non-blocking JSON-Lines subprocess bot wrapper with timeout enforcement and telemetry stats.
pub struct SubprocessBot {
    command: String,
    child: Option<Child>,
    stdin: Option<BufWriter<ChildStdin>>,
    rx: Receiver<String>,
    timeout: Duration,
    timeouts: u64,
    total_ticks: u64,
    total_latency_us: u64,
    max_latency_us: u64,
    last_thought: Option<String>,
    alive: bool,
}

impl SubprocessBot {
    pub fn spawn(command: &str, timeout: Duration) -> Result<Self, String> {
        let args = split_command_args(command);
        let Some((program, rest)) = args.split_first() else {
            return Err("bot command is empty".to_string());
        };

        let mut child = Command::new(program)
            .args(rest)
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("failed to spawn `{command}`: {e}"))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| format!("failed to open stdin for `{command}`"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("failed to open stdout for `{command}`"))?;

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::with_capacity(256);
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buf);
                        let trimmed = line.trim_end_matches(&['\r', '\n'][..]).to_string();
                        if tx.send(trimmed).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        Ok(Self {
            command: command.to_string(),
            child: Some(child),
            stdin: Some(BufWriter::new(stdin)),
            rx,
            timeout,
            timeouts: 0,
            total_ticks: 0,
            total_latency_us: 0,
            max_latency_us: 0,
            last_thought: None,
            alive: true,
        })
    }

    /// Convenience wrapper to spawn a built-in `EmbeddedBotKind` persona directly from memory.
    pub fn spawn_embedded(
        kind: crate::builtin_bots::EmbeddedBotKind,
        timeout: Duration,
    ) -> Result<Self, String> {
        Self::spawn_embedded_python(kind.label(), kind.payload_b64(), kind.mask_key(), timeout)
    }

    /// Spawns a built-in embedded black-box Python bot via an isolated in-memory pipe
    /// (`python -I -B`) without writing any source files to disk or exposing source on argv.
    pub fn spawn_embedded_python(
        label: &str,
        payload_b64: &str,
        mask_key: u8,
        timeout: Duration,
    ) -> Result<Self, String> {
        const BOOTSTRAP: &str = "import base64,sys,zlib;k=int(sys.argv[1]);r=base64.b64decode(sys.stdin.readline().strip());s=zlib.decompress(bytes((b^((k+i*37)&255))for i,b in enumerate(r))).decode('utf-8');exec(compile(s,'<bot>','exec'),{'__name__':'__main__'})";
        let key_arg = mask_key.to_string();

        let mut last_err = String::new();
        let mut spawned: Option<Child> = None;
        for prog in ["python", "python3"] {
            match Command::new(prog)
                .args(["-I", "-B", "-c", BOOTSTRAP, &key_arg, label])
                .env("PYTHONUTF8", "1")
                .env("PYTHONIOENCODING", "utf-8")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
            {
                Ok(child) => {
                    spawned = Some(child);
                    break;
                }
                Err(e) => {
                    last_err = format!("{prog}: {e}");
                }
            }
        }

        let mut child = spawned.ok_or_else(|| {
            format!("failed to spawn built-in bot `{label}` (requires Python 3 on PATH): {last_err}")
        })?;

        let stdin_raw = child
            .stdin
            .take()
            .ok_or_else(|| format!("failed to open stdin for built-in bot `{label}`"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("failed to open stdout for built-in bot `{label}`"))?;

        let mut stdin = BufWriter::new(stdin_raw);
        stdin
            .write_all(payload_b64.trim().as_bytes())
            .and_then(|()| stdin.write_all(b"\n"))
            .and_then(|()| stdin.flush())
            .map_err(|e| format!("failed to initialize built-in bot `{label}`: {e}"))?;

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::with_capacity(256);
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buf);
                        let trimmed = line.trim_end_matches(&['\r', '\n'][..]).to_string();
                        if tx.send(trimmed).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        Ok(Self {
            command: format!("builtin:{label}"),
            child: Some(child),
            stdin: Some(stdin),
            rx,
            timeout,
            timeouts: 0,
            total_ticks: 0,
            total_latency_us: 0,
            max_latency_us: 0,
            last_thought: None,
            alive: true,
        })
    }

    /// Sends one `TickObservation` JSON line and waits up to `timeout` for a `BotAction` reply.
    /// Never deadlocks even if the child stalls or exits early.
    pub fn step(&mut self, obs: &TickObservation) -> TankInput {
        if !self.alive {
            return TankInput::default();
        }

        // Discard any late responses from previously timed-out ticks.
        while self.rx.try_recv().is_ok() {}

        let payload = match serde_json::to_string(obs) {
            Ok(s) => s,
            Err(_) => return TankInput::default(),
        };

        let Some(stdin) = self.stdin.as_mut() else {
            self.alive = false;
            return TankInput::default();
        };

        if stdin.write_all(payload.as_bytes()).is_err()
            || stdin.write_all(b"\n").is_err()
            || stdin.flush().is_err()
        {
            self.alive = false;
            return TankInput::default();
        }

        let start = Instant::now();
        self.total_ticks = self.total_ticks.saturating_add(1);

        match self.rx.recv_timeout(self.timeout) {
            Ok(line) => {
                let elapsed_us = start.elapsed().as_micros() as u64;
                self.total_latency_us = self.total_latency_us.saturating_add(elapsed_us);
                self.max_latency_us = self.max_latency_us.max(elapsed_us);

                match serde_json::from_str::<BotAction>(&line) {
                    Ok(action) => {
                        if let Some(thought) = action.truncated_thought() {
                            if !thought.is_empty() {
                                self.last_thought = Some(thought);
                            }
                        }
                        action.to_tank_input()
                    }
                    Err(_) => TankInput::default(),
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                self.timeouts = self.timeouts.saturating_add(1);
                let elapsed_us = self.timeout.as_micros() as u64;
                self.total_latency_us = self.total_latency_us.saturating_add(elapsed_us);
                self.max_latency_us = self.max_latency_us.max(elapsed_us);
                TankInput::default()
            }
            Err(RecvTimeoutError::Disconnected) => {
                self.alive = false;
                TankInput::default()
            }
        }
    }

    /// Sends the SDK v1 match-end message `{"protocol":1,"type":"end","scores":[...]}`.
    pub fn send_end(&mut self, scores: &[u64]) {
        if !self.alive {
            return;
        }
        let msg = EndMessage::new(scores.to_vec());
        if let (Some(stdin), Ok(payload)) = (self.stdin.as_mut(), serde_json::to_string(&msg)) {
            let _ = stdin.write_all(payload.as_bytes());
            let _ = stdin.write_all(b"\n");
            let _ = stdin.flush();
        }
    }

    /// Cleanly closes stdin and terminates the child process if still running.
    pub fn shutdown(&mut self) {
        self.alive = false;
        self.stdin.take();
        if let Some(mut child) = self.child.take() {
            // Give the process a tiny grace window to exit on EOF after `end`.
            for _ in 0..4 {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                thread::sleep(Duration::from_millis(5));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub fn command(&self) -> &str {
        &self.command
    }

    pub fn is_alive(&self) -> bool {
        self.alive
    }

    pub fn timeouts(&self) -> u64 {
        self.timeouts
    }

    pub fn total_ticks(&self) -> u64 {
        self.total_ticks
    }

    pub fn total_latency_us(&self) -> u64 {
        self.total_latency_us
    }

    pub fn max_latency_us(&self) -> u64 {
        self.max_latency_us
    }

    pub fn avg_latency_ms(&self) -> f64 {
        if self.total_ticks == 0 {
            0.0
        } else {
            (self.total_latency_us as f64 / self.total_ticks as f64) / 1000.0
        }
    }

    pub fn max_latency_ms(&self) -> f64 {
        self.max_latency_us as f64 / 1000.0
    }

    pub fn last_thought(&self) -> Option<&str> {
        self.last_thought.as_deref()
    }
}

impl Drop for SubprocessBot {
    fn drop(&mut self) {
        self.shutdown();
    }
}
