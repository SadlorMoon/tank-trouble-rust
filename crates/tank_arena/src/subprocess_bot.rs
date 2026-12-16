//! Windows-safe non-blocking JSON-Lines subprocess bot runner.

use std::io::{BufRead, BufReader, BufWriter, Read, Write};
#[cfg(windows)]
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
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
    pub thought: Option<String>,
    pub timed_out: bool,
}

/// Per seat, per fault kind, across the entire match. Totals keep counting after the sample fills.
pub const FAULT_SAMPLE_LIMIT: usize = 32;

#[derive(Default)]
struct Faults {
    count: u64,
    first: Vec<[u64; 2]>,
}

impl Faults {
    fn record(&mut self, round: u64, tick: u64) {
        self.count = self.count.saturating_add(1);
        if self.first.len() < FAULT_SAMPLE_LIMIT {
            self.first.push([round, tick]);
        }
    }
}

struct Reply {
    received: Instant,
    bytes: Vec<u8>,
}

/// One of the first timeouts, and when its reply did come in after all.
struct LateReply {
    round: u64,
    tick: u64,
    start: Instant,
    reply_ms: Option<f64>,
}

enum Request {
    Step(String),
    End(String, SyncSender<()>),
}

// An observation's deadline is inclusive. Do not timestamp it at dequeue/JSON parse.
fn receive_before(rx: &Receiver<Reply>, deadline: Instant, now: Instant)
    -> Result<Reply, RecvTimeoutError> {
    // Even if the consumer has been descheduled, a complete line may already be queued.
    let line = rx.recv_timeout(deadline.saturating_duration_since(now))?;
    if line.received > deadline {
        return Err(RecvTimeoutError::Timeout);
    }
    Ok(line)
}

pub const END_WINDOW: Duration = Duration::from_millis(500);

/// Most bytes of one bot's stderr kept per game.
pub const STDERR_LIMIT: usize = 1 << 20;

fn keep_stderr(mut stderr: std::process::ChildStderr, mut log: std::fs::File) {
    let mut buf = [0u8; 8192];
    let mut kept = 0usize;
    loop {
        let n = match stderr.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if kept < STDERR_LIMIT {
            let take = n.min(STDERR_LIMIT - kept);
            if log.write_all(&buf[..take]).is_err() {
                kept = STDERR_LIMIT;
                continue;
            }
            kept += take;
            if kept == STDERR_LIMIT {
                let _ = log.write_all(b"\n[stderr cut here: over 1 MiB]\n");
            }
        }
    }
}

/// Non-blocking JSON-Lines subprocess bot wrapper with timeout enforcement and telemetry stats.
pub struct SubprocessBot {
    command: String,
    child: Option<Child>,
    writer: Option<SyncSender<Request>>,
    crashed_at: Option<(u64, u64)>,
    invalid_replies: Faults,
    rx: Receiver<Reply>,
    max_processed_us: u64,
    last_received_at: Option<Instant>,
    timeout: Duration,
    /// Longest wait for a round's tick 0; zero keeps it at `timeout`.
    round_start_wait: Duration,
    timeouts: Faults,
    late_replies: Vec<LateReply>,
    total_ticks: u64,
    total_latency_us: u64,
    max_latency_us: u64,
    /// Tick-0 steps that had the longer wait, kept out of the per-tick latency stats.
    round_start_steps: u64,
    round_start_max_us: u64,
    last_thought: Option<String>,
    alive: bool,
}

impl SubprocessBot {
    pub fn spawn(command: &str, timeout: Duration) -> Result<Self, String> {
        Self::spawn_in(command,timeout,None)
    }
    pub fn spawn_in(command:&str,timeout:Duration,dir:Option<&std::path::Path>)->Result<Self,String>{
        Self::spawn_logged(command, timeout, dir, None)
    }

    /// Like `spawn_in`; with `stderr_file`, what the bot writes to stderr is kept there
    /// (at most `STDERR_LIMIT` bytes; the rest is read and dropped so the bot never blocks).
    pub fn spawn_logged(
        command: &str,
        timeout: Duration,
        dir: Option<&std::path::Path>,
        stderr_file: Option<&std::path::Path>,
    ) -> Result<Self, String> {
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

        // With a per-seat cwd, resolve a packaged executable before Command::spawn.
        // Windows does not use the child cwd when resolving the executable.
        let in_dir = dir.map(|d|d.join(&resolved_program))
            .filter(|p| p.is_file() && !is_generic_python_command(program))
            .map(|p|p.canonicalize()).transpose()
            .map_err(|e| format!("cannot resolve bot executable: {e}"))?;
        let mut cmd = Command::new(in_dir.as_deref().unwrap_or_else(||std::path::Path::new(&resolved_program)));
        if let Some(directory)=dir{cmd.current_dir(directory);}
        cmd.env("PYTHONDONTWRITEBYTECODE","1");
        cmd.args(rest)
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(if stderr_file.is_some() { Stdio::piped() } else { Stdio::null() });
        configure_hidden_window(&mut cmd);
        let log = stderr_file
            .map(|path| {
                std::fs::File::create(path)
                    .map_err(|e| format!("cannot create bot stderr file {}: {e}", path.display()))
            })
            .transpose()?;

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn `{command}` (via `{resolved_program}`): {e}"))?;
        if let (Some(log), Some(stderr)) = (log, child.stderr.take()) {
            thread::spawn(move || keep_stderr(stderr, log));
        }

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| format!("failed to open stdin for `{command}`"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("failed to open stdout for `{command}`"))?;

        Ok(Self::from_pipes(command.to_owned(), child, stdin, stdout, None, timeout))
    }

    fn from_pipes(command: String, child: Child, stdin: ChildStdin, stdout: ChildStdout,
                  bootstrap: Option<String>, timeout: Duration) -> Self {
        // One pending observation at most: the tick thread never writes an OS pipe.
        let (writer, requests) = mpsc::sync_channel::<Request>(1);
        thread::spawn(move || {
            let mut sink = BufWriter::new(stdin);
            let mut send = |line: &str| -> std::io::Result<()> {
                sink.write_all(line.as_bytes())?; sink.write_all(b"\n")?; sink.flush()
            };
            if let Some(first) = bootstrap { if send(&first).is_err() { return; } }
            for request in requests {
                match request {
                    Request::Step(line) => if send(&line).is_err() { break; },
                    Request::End(line, ack) => {
                        if send(&line).is_ok() { let _ = ack.send(()); }
                        break;
                    }
                }
            }
        });
        let (tx, rx) = mpsc::sync_channel(4);
        thread::spawn(move || {
            const MAX_REPLY: usize = 16 * 1024;
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::with_capacity(256);
            loop {
                buf.clear();
                match (&mut reader).take((MAX_REPLY + 1) as u64).read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let received = Instant::now();
                        if n > MAX_REPLY || buf.last() != Some(&b'\n') { break; }
                        if tx.send(Reply { received, bytes: buf.clone() }).is_err() { break; }
                    }
                }
            }
        });
        Self {
            command, child: Some(child), writer: Some(writer), crashed_at: None, invalid_replies: Faults::default(),
            rx,
            last_received_at: None,
            max_processed_us: 0,
            timeout,
            round_start_wait: Duration::ZERO,
            timeouts: Faults::default(),
            late_replies: Vec::new(),
            total_ticks: 0,
            total_latency_us: 0,
            max_latency_us: 0,
            round_start_steps: 0,
            round_start_max_us: 0,
            last_thought: None,
            alive: true,
        }
    }

    /// Convenience wrapper to spawn a built-in `EmbeddedBotKind` persona directly from memory.
    #[cfg(feature = "game-bots")]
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

        Ok(Self::from_pipes(format!("builtin:{label}"), child, stdin_raw, stdout,
                            Some(payload_b64.trim().to_owned()), timeout))
    }

    fn failed(&mut self, obs: &TickObservation) -> SubprocessStepOutcome {
        self.crashed_at.get_or_insert((obs.round, obs.tick));
        self.alive = false;
        SubprocessStepOutcome { timed_out: true, ..Default::default() }
    }

    pub fn crashed_at(&self) -> Option<(u64,u64)> { self.crashed_at }
    pub fn invalid_replies(&self) -> u64 { self.invalid_replies.count }

    pub fn first_invalid_reply_ticks(&self) -> &[[u64; 2]] { &self.invalid_replies.first }
    pub fn first_timeout_ticks(&self) -> &[[u64; 2]] { &self.timeouts.first }
    /// For each of `first_timeout_ticks`: how many ms after that tick was sent its reply
    /// came in anyway, or `None` if it never came before the bot's next answer.
    pub fn first_timeout_reply_ms(&self) -> Vec<Option<f64>> {
        self.late_replies.iter().map(|late| late.reply_ms).collect()
    }

    /// Let each round's tick 0 wait up to `wait` when that is longer than the per-tick
    /// limit, for interpreters and wasm runtimes that warm up on the first state.
    /// Only local arena games set this; live rooms keep every tick at the limit.
    pub fn set_round_start_wait(&mut self, wait: Duration) {
        self.round_start_wait = wait;
    }

    fn long_wait(&self, obs: &TickObservation) -> bool {
        obs.tick == 0 && self.round_start_wait > self.timeout
    }

    /// Per-tick stats leave out the longer tick-0 waits, which are kept on their own.
    fn note_latency(&mut self, long: bool, reply_us: u64, processed_us: u64) {
        if long {
            self.round_start_steps = self.round_start_steps.saturating_add(1);
            self.round_start_max_us = self.round_start_max_us.max(reply_us);
        } else {
            self.max_processed_us = self.max_processed_us.max(processed_us);
            self.total_latency_us = self.total_latency_us.saturating_add(reply_us);
            self.max_latency_us = self.max_latency_us.max(reply_us);
        }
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
        self.step_outcome_since(obs, Instant::now())
    }

    /// Bridge and room pass the dispatch instant so a queued worker cannot restart the budget.
    pub fn step_outcome_since(&mut self, obs: &TickObservation, start: Instant) -> SubprocessStepOutcome {
        self.last_received_at = None;
        if !self.alive { return self.failed(obs); }
        for _ in 0..4 {
            let Ok(line) = self.rx.try_recv() else { break };
            self.note_late(&line);
        }
        let long = self.long_wait(obs);
        let deadline = start + if long { self.round_start_wait } else { self.timeout };
        self.total_ticks = self.total_ticks.saturating_add(1);
        if Instant::now() > deadline { return self.timeout_outcome(obs, start); }
        let Ok(payload) = serde_json::to_string(obs) else { return self.failed(obs) };
        let Some(writer) = &self.writer else { return self.failed(obs) };
        match writer.try_send(Request::Step(payload)) {
            Ok(()) => (),
            Err(TrySendError::Disconnected(_)) => return self.failed(obs),
            Err(TrySendError::Full(_)) => return self.timeout_outcome(obs, start),
        }
        loop {
            match receive_before(&self.rx, deadline, Instant::now()) {
                Ok(line) => {
                    if line.received < start { self.note_late(&line); continue; }
                    let parsed = serde_json::from_slice::<BotAction>(&line.bytes);
                    let elapsed_us = line.received.duration_since(start).as_micros() as u64;
                    match parsed {
                        Ok(action) => {
                            if let Some(reply_round) = action.round {
                                if reply_round != obs.round {
                                    // Stale reply from a previous round (whose tick number may exceed obs.tick).
                                    self.note_late(&line);
                                    continue;
                                }
                            }
                            if let Some(reply_tick) = action.tick {
                                if reply_tick != obs.tick {
                                    // Explicit mismatched tick echo (including late previous-round replies with
                                    // tick > obs.tick from bots that omit `round`): discard and keep waiting.
                                    self.note_late(&line);
                                    continue;
                                }
                            }

                            self.last_received_at = Some(line.received);
                            self.note_latency(long, elapsed_us, start.elapsed().as_micros() as u64);
                            if let Some(thought)=action.truncated_thought(){
                                self.last_thought=(!thought.is_empty()).then_some(thought);
                            }
                            return SubprocessStepOutcome {
                                input: action.to_tank_input(),
                                say: action.sanitized_say(),
                                thought: action.truncated_thought(),
                                timed_out: false,
                            };
                        }
                        Err(_) => {
                            self.last_received_at = Some(line.received);
                            self.note_latency(long, elapsed_us, start.elapsed().as_micros() as u64);
                            self.invalid_replies.record(obs.round, obs.tick);
                            return SubprocessStepOutcome { timed_out: true, ..Default::default() };
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => return self.timeout_outcome(obs, start),
                Err(RecvTimeoutError::Disconnected) => {
                    return self.failed(obs);
                }
            }
        }
    }

    fn timeout_outcome(&mut self, obs: &TickObservation, start: Instant) -> SubprocessStepOutcome {
        self.timeouts.record(obs.round, obs.tick);
        if self.late_replies.len() < FAULT_SAMPLE_LIMIT {
            self.late_replies.push(LateReply { round: obs.round, tick: obs.tick, start, reply_ms: None });
        }
        let long = self.long_wait(obs);
        let cost = if long { self.round_start_wait } else { self.timeout }.as_micros() as u64;
        self.note_latency(long, cost, 0);
        SubprocessStepOutcome { timed_out: true, ..Default::default() }
    }

    /// A reply that came too late: if it answers one of the recorded timeouts, note when.
    /// A reply that names its tick goes to that tick; one that does not, to the oldest open one.
    fn note_late(&mut self, line: &Reply) {
        if self.late_replies.iter().all(|late| late.reply_ms.is_some()) { return; }
        let tag = serde_json::from_slice::<BotAction>(&line.bytes).ok().map(|a| (a.round, a.tick));
        let open = |late: &&mut LateReply| late.reply_ms.is_none() && line.received >= late.start;
        let found = match tag {
            Some((round, Some(tick))) => self.late_replies.iter_mut().filter(open)
                .find(|late| late.tick == tick && round.is_none_or(|r| r == late.round)),
            _ => self.late_replies.iter_mut().find(|late| open(late)),
        };
        if let Some(late) = found {
            late.reply_ms = Some(line.received.duration_since(late.start).as_micros() as f64 / 1000.0);
        }
    }

    pub fn last_received_at(&self) -> Option<Instant> { self.last_received_at }
    pub fn max_processed_latency_ms(&self) -> f64 { self.max_processed_us as f64 / 1000.0 }

    /// One shared bound covers queue space, actual flush, EOF and process exit.
    pub fn send_end(&mut self, scores: &[u64]) -> &'static str {
        let status = self.finish(scores, END_WINDOW);
        if status != "ok" { eprintln!("bot end: {status}"); }
        self.shutdown();
        status
    }

    fn finish(&mut self, scores: &[u64], window: Duration) -> &'static str {
        if !self.alive { return "not_running"; }
        let Some(writer) = self.writer.take() else { return "not_running" };
        let deadline = Instant::now() + window;
        let (tx, rx) = mpsc::sync_channel(1);
        let payload = serde_json::to_string(&EndMessage::new(scores.to_vec())).unwrap();
        let mut request = Request::End(payload, tx);
        loop {
            match writer.try_send(request) {
                Ok(()) => break,
                Err(TrySendError::Disconnected(_)) => return "write_failed",
                Err(TrySendError::Full(r)) => request = r,
            }
            if Instant::now() >= deadline { return "timeout"; }
            thread::sleep(Duration::from_millis(1));
        }
        drop(writer);
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(()) => (),
            Err(RecvTimeoutError::Timeout) => return "timeout",
            Err(RecvTimeoutError::Disconnected) => return "write_failed",
        }
        let Some(child) = self.child.as_mut() else { return "not_running" };
        loop {
            match child.try_wait() {
                Ok(Some(code)) if code.success() => return "ok",
                Ok(Some(_)) | Err(_) => return "exit_failed",
                Ok(None) if Instant::now() >= deadline => return "timeout",
                Ok(None) => thread::sleep(Duration::from_millis(2)),
            }
        }
    }

    /// Cleanly closes stdin and terminates the child process if still running.
    pub fn shutdown(&mut self) {
        self.alive = false;
        self.writer.take();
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
        self.timeouts.count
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
        let ticks = self.total_ticks.saturating_sub(self.round_start_steps);
        if ticks == 0 {
            0.0
        } else {
            (self.total_latency_us as f64 / ticks as f64) / 1000.0
        }
    }

    /// Slowest reply to a round's tick 0 under the longer wait (0 if none had it).
    pub fn round_start_max_ms(&self) -> f64 {
        self.round_start_max_us as f64 / 1000.0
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

#[cfg(test)]
mod fault_sample_tests {
    use super::*;
    #[test]
    fn capped_across_rounds_without_losing_totals() {
        let mut log = Faults::default();
        for r in 1..=2 { for t in 0..20 { log.record(r,t); } }
        assert_eq!(log.count, 40);
        assert_eq!(log.first, (1..=2).flat_map(|r| (0..20).map(move |t| [r,t])).take(FAULT_SAMPLE_LIMIT).collect::<Vec<_>>());
        let guide = include_str!("../../../docs/BOT_SDK_4399_指南.md").replace("\r\n", "\n");
        assert!(guide.contains(&format!("每席每类跨整场只保留最早的 {} 条", FAULT_SAMPLE_LIMIT)));
    }
}

#[cfg(test)]
mod deadline_tests {
    use super::*;
    #[test]
    fn inclusive_deadline_uses_reader_time_not_consumer_time() {
        let start = Instant::now();
        let deadline = start + Duration::from_millis(crate::DEFAULT_BOT_TIMEOUT_MS);
        let ns = Duration::from_nanos(1);
        for (received, now, accepted) in [
            (deadline-ns, start, true), (deadline, start, true),
            (deadline+ns, start, false), (deadline-ns, deadline+ns, true),
        ] {
            let (tx, rx) = mpsc::sync_channel(1);
            tx.send(Reply { received, bytes: vec![] }).unwrap();
            assert_eq!(receive_before(&rx, deadline, now).is_ok(), accepted);
        }
    }

    #[test]
    fn end_window_is_distinct_from_step_timeouts() {
        for (delay, expected) in [("0", "ok"), ("0.1", "ok"), ("3", "timeout")] {
            let cmd = format!(r#"python -u -c "import sys,time,json; assert json.loads(sys.stdin.readline())['type']=='end'; time.sleep({delay})""#);
            let mut bot = SubprocessBot::spawn(&cmd, Duration::from_millis(25)).unwrap();
            assert_eq!(bot.send_end(&[1,0]), expected);
            assert_eq!(bot.timeouts(), 0);
        }
    }
}
