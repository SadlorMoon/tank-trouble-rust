//! Windows-safe non-blocking JSON-Lines subprocess bot runner.

use std::io::{BufRead, BufReader, BufWriter, Write};
#[cfg(windows)]
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use tank_core::TankInput;

use crate::protocol::{BotAction, EndMessage, TickObservation};

#[cfg(windows)]
fn configure_hidden_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn configure_hidden_window(_cmd: &mut Command) {}

fn probe_python3(program: &str) -> bool {
    let mut cmd = Command::new(program);
    cmd.args([
        "-I",
        "-c",
        "import sys; raise SystemExit(0 if sys.version_info[0] >= 3 else 1)",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    configure_hidden_window(&mut cmd);
    cmd.status().is_ok_and(|s| s.success())
}

fn is_windows_store_stub(path: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        let lower = path.to_string_lossy().to_ascii_lowercase();
        lower.contains(r"\microsoft\windowsapps\")
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// Resolves a verified, runnable Python 3 interpreter path once per process.
///
/// On Windows 11, `%LOCALAPPDATA%\Microsoft\WindowsApps\python.exe` often precedes the real
/// Python installation on `%PATH%` and exits immediately with code 9009 (Microsoft Store stub),
/// which would otherwise fool `Command::new("python").spawn()` into succeeding while every bot
/// stalls forever. This resolver skips Store stubs, probes every candidate with `CREATE_NO_WINDOW`,
/// and checks `py -3` as well as standard Python 3 install directories.
pub fn resolve_python_executable() -> Option<String> {
    static RESOLVED: OnceLock<Option<String>> = OnceLock::new();
    RESOLVED
        .get_or_init(|| {
            if let Ok(explicit) = std::env::var("TANK_PYTHON") {
                let trimmed = explicit.trim();
                if !trimmed.is_empty() && probe_python3(trimmed) {
                    return Some(trimmed.to_string());
                }
            }

            let mut candidates: Vec<String> = Vec::new();
            let mut push_unique = |cand: String| {
                if !cand.is_empty() && !candidates.iter().any(|c| c.eq_ignore_ascii_case(&cand)) {
                    candidates.push(cand);
                }
            };

            if let Some(path_os) = std::env::var_os("PATH") {
                #[cfg(windows)]
                let names = ["python.exe", "python3.exe"];
                #[cfg(not(windows))]
                let names = ["python3", "python"];
                for dir in std::env::split_paths(&path_os) {
                    for name in names {
                        let full = dir.join(name);
                        if full.is_file() && !is_windows_store_stub(&full) {
                            push_unique(full.to_string_lossy().into_owned());
                        }
                    }
                }
            }

            #[cfg(windows)]
            {
                // Query the official Windows Python Launcher (`py -3`) for the real executable path.
                let mut py_cmd = Command::new("py");
                py_cmd
                    .args(["-3", "-c", "import sys; print(sys.executable)"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                configure_hidden_window(&mut py_cmd);
                if let Ok(out) = py_cmd.output() {
                    if out.status.success() {
                        let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
                        if !line.is_empty() && !is_windows_store_stub(std::path::Path::new(&line)) {
                            push_unique(line);
                        }
                    }
                }

                // Fallback scan of common Windows Python 3 installation folders.
                let mut roots: Vec<PathBuf> = Vec::new();
                if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
                    roots.push(PathBuf::from(local_app).join("Programs").join("Python"));
                }
                if let Ok(prog_files) = std::env::var("ProgramFiles") {
                    roots.push(PathBuf::from(prog_files));
                }
                roots.push(PathBuf::from(r"C:\"));
                for root in roots {
                    if let Ok(entries) = std::fs::read_dir(&root) {
                        let mut dirs: Vec<PathBuf> = entries
                            .flatten()
                            .map(|e| e.path())
                            .filter(|p| {
                                p.is_dir()
                                    && p.file_name()
                                        .and_then(|n| n.to_str())
                                        .is_some_and(|n| {
                                            n.to_ascii_lowercase().starts_with("python3")
                                        })
                            })
                            .collect();
                        dirs.sort();
                        dirs.reverse(); // Prefer newest Python 3.x
                        for d in dirs {
                            let exe = d.join("python.exe");
                            if exe.is_file() {
                                push_unique(exe.to_string_lossy().into_owned());
                            }
                        }
                    }
                }
            }

            #[cfg(not(windows))]
            {
                push_unique("python3".to_string());
                push_unique("python".to_string());
            }

            candidates.into_iter().find(|cand| probe_python3(cand))
        })
        .clone()
}

fn is_generic_python_command(program: &str) -> bool {
    matches!(
        program.to_ascii_lowercase().as_str(),
        "python" | "python3" | "python.exe" | "python3.exe"
    )
}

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubprocessStepOutcome {
    pub input: TankInput,
    pub say: Option<String>,
    pub timed_out: bool,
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

        let resolved_program: String = if is_generic_python_command(program) {
            resolve_python_executable().ok_or_else(|| {
                format!("failed to spawn `{command}`: no working Python 3 executable found on system")
            })?
        } else {
            program.clone()
        };

        let mut cmd = Command::new(&resolved_program);
        cmd.args(rest)
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        configure_hidden_window(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn `{command}` (via `{resolved_program}`): {e}"))?;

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

        let python = resolve_python_executable().ok_or_else(|| {
            format!("failed to spawn built-in bot `{label}`: no working Python 3 executable found")
        })?;

        let mut cmd = Command::new(&python);
        cmd.args(["-I", "-B", "-c", BOOTSTRAP, &key_arg, label])
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        configure_hidden_window(&mut cmd);

        let mut child = cmd.spawn().map_err(|e| {
            format!("failed to spawn built-in bot `{label}` (via `{python}`): {e}")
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
    pub fn step(&mut self, obs: &TickObservation) -> TankInput {
        self.step_outcome(obs).input
    }

    /// Sends one `TickObservation` JSON line and waits up to `timeout` for a `BotAction` reply,
    /// returning the 5-key `input`, sanitized optional `say` text, and whether the tick timed out.
    ///
    /// - Bots that echo `tick` (and optionally `round`) get exact frame alignment: replies from a
    ///   mismatched `round` or with `reply_tick != obs.tick` are discarded while continuing to wait
    ///   until the tick deadline.
    /// - Legacy untagged bots (`tick == None`) are accepted directly after draining pre-buffered
    ///   lines, so bots that skip stale queued ticks never fall into a permanent timeout cascade.
    pub fn step_outcome(&mut self, obs: &TickObservation) -> SubprocessStepOutcome {
        if !self.alive {
            return SubprocessStepOutcome::default();
        }

        // Drain any late responses that already arrived from previously timed-out ticks.
        while self.rx.try_recv().is_ok() {}

        let payload = match serde_json::to_string(obs) {
            Ok(s) => s,
            Err(_) => return SubprocessStepOutcome::default(),
        };

        let Some(stdin) = self.stdin.as_mut() else {
            self.alive = false;
            return SubprocessStepOutcome::default();
        };

        if stdin.write_all(payload.as_bytes()).is_err()
            || stdin.write_all(b"\n").is_err()
            || stdin.flush().is_err()
        {
            self.alive = false;
            return SubprocessStepOutcome::default();
        }

        let start = Instant::now();
        let deadline = start + self.timeout;
        self.total_ticks = self.total_ticks.saturating_add(1);

        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(remaining) {
                Ok(line) => {
                    let parsed = serde_json::from_str::<BotAction>(&line);
                    match parsed {
                        Ok(action) => {
                            if let Some(reply_round) = action.round {
                                if reply_round != obs.round {
                                    // Stale reply from a previous round (whose tick number may exceed obs.tick).
                                    continue;
                                }
                            }
                            if let Some(reply_tick) = action.tick {
                                if reply_tick != obs.tick {
                                    // Explicit mismatched tick echo (including late previous-round replies with
                                    // tick > obs.tick from bots that omit `round`): discard and keep waiting.
                                    continue;
                                }
                            }

                            let elapsed_us = start.elapsed().as_micros() as u64;
                            self.total_latency_us = self.total_latency_us.saturating_add(elapsed_us);
                            self.max_latency_us = self.max_latency_us.max(elapsed_us);
                            if let Some(thought) = action.truncated_thought() {
                                if !thought.is_empty() {
                                    self.last_thought = Some(thought);
                                }
                            }
                            return SubprocessStepOutcome {
                                input: action.to_tank_input(),
                                say: action.sanitized_say(),
                                timed_out: false,
                            };
                        }
                        Err(_) => {
                            let elapsed_us = start.elapsed().as_micros() as u64;
                            self.total_latency_us = self.total_latency_us.saturating_add(elapsed_us);
                            self.max_latency_us = self.max_latency_us.max(elapsed_us);
                            return SubprocessStepOutcome::default();
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.timeouts = self.timeouts.saturating_add(1);
                    let elapsed_us = self.timeout.as_micros() as u64;
                    self.total_latency_us = self.total_latency_us.saturating_add(elapsed_us);
                    self.max_latency_us = self.max_latency_us.max(elapsed_us);
                    return SubprocessStepOutcome {
                        input: TankInput::default(),
                        say: None,
                        timed_out: true,
                    };
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.alive = false;
                    return SubprocessStepOutcome::default();
                }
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
