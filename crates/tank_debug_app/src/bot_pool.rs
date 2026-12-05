//! Non-blocking per-slot subprocess bot pool for Live Cricket Mode and Online Bot Bridge.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tank_arena::builtin_bots::EmbeddedBotKind;
use tank_arena::{build_tick_observation, BotSpec, SubprocessBot, TickObservation};
use tank_core::{Battle, RenderSnapshot, TankId, TankInput};

/// Extended bot slot specification for desktop Live Cricket and Online Bot Bridge modes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DesktopBotSpec {
    Human,
    Arena(BotSpec),
}

impl DesktopBotSpec {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("human") {
            return Ok(Self::Human);
        }
        BotSpec::parse(trimmed).map(Self::Arena).map_err(|_| {
            format!(
                "invalid --bot spec `{raw}` (expected `laika`, `human`, `dummy`, or `cmd:<COMMAND>`)"
            )
        })
    }

    pub fn default_name(&self, slot: usize) -> String {
        match self {
            Self::Human => format!("P{}", slot + 1),
            Self::Arena(spec) => spec.default_name(slot),
        }
    }

    pub fn command(&self) -> Option<&str> {
        match self {
            Self::Arena(BotSpec::Command(cmd)) => Some(cmd.as_str()),
            _ => None,
        }
    }

    pub fn embedded_kind(&self) -> Option<EmbeddedBotKind> {
        match self {
            Self::Arena(BotSpec::Master) => Some(EmbeddedBotKind::Master),
            Self::Arena(BotSpec::Sniper) => Some(EmbeddedBotKind::Sniper),
            Self::Arena(BotSpec::Rusher) => Some(EmbeddedBotKind::Rusher),
            Self::Arena(BotSpec::Trapper) => Some(EmbeddedBotKind::Trapper),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BotSlotStatus {
    pub input: TankInput,
    pub thought: Option<String>,
    pub avg_latency_ms: f64,
    pub timeouts: u64,
    pub alive: bool,
    pub completed_ticks: u64,
}

enum WorkerCmd {
    Observe(TickObservation),
    End(Vec<u64>),
}

struct WorkerReply {
    input: TankInput,
    thought: Option<String>,
    avg_latency_ms: f64,
    timeouts: u64,
    alive: bool,
}

struct SlotWorker {
    cmd_tx: Option<SyncSender<WorkerCmd>>,
    reply_rx: Receiver<WorkerReply>,
    handle: Option<JoinHandle<()>>,
    in_flight: bool,
    pending_obs: Option<TickObservation>,
    status: BotSlotStatus,
}

impl SlotWorker {
    fn spawn(slot: usize, command: &str, timeout: Duration) -> Result<Self, String> {
        let bot = SubprocessBot::spawn(command, timeout)?;
        Self::from_bot(slot, bot)
    }

    fn spawn_embedded(slot: usize, kind: EmbeddedBotKind, timeout: Duration) -> Result<Self, String> {
        let bot = SubprocessBot::spawn_embedded_python(
            kind.label(),
            kind.payload_b64(),
            kind.mask_key(),
            timeout,
        )?;
        Self::from_bot(slot, bot)
    }

    fn from_bot(slot: usize, mut bot: SubprocessBot) -> Result<Self, String> {
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<WorkerCmd>(1);
        let (reply_tx, reply_rx) = mpsc::sync_channel::<WorkerReply>(4);

        let handle = thread::Builder::new()
            .name(format!("tank-bot-slot-{slot}"))
            .spawn(move || {
                while let Ok(cmd) = cmd_rx.recv() {
                    match cmd {
                        WorkerCmd::Observe(obs) => {
                            let input = bot.step(&obs);
                            let reply = WorkerReply {
                                input,
                                thought: bot.last_thought().map(str::to_string),
                                avg_latency_ms: bot.avg_latency_ms(),
                                timeouts: bot.timeouts(),
                                alive: bot.is_alive(),
                            };
                            if reply_tx.send(reply).is_err() {
                                break;
                            }
                        }
                        WorkerCmd::End(scores) => {
                            bot.send_end(&scores);
                        }
                    }
                }
                bot.shutdown();
            })
            .map_err(|e| format!("failed to spawn bot worker thread for slot {slot}: {e}"))?;

        Ok(Self {
            cmd_tx: Some(cmd_tx),
            reply_rx,
            handle: Some(handle),
            in_flight: false,
            pending_obs: None,
            status: BotSlotStatus {
                alive: true,
                ..BotSlotStatus::default()
            },
        })
    }

    fn apply_reply(&mut self, reply: WorkerReply) {
        self.in_flight = false;
        self.status.input = reply.input;
        self.status.thought = reply.thought;
        self.status.avg_latency_ms = reply.avg_latency_ms;
        self.status.timeouts = reply.timeouts;
        self.status.alive = reply.alive;
        self.status.completed_ticks = self.status.completed_ticks.saturating_add(1);
    }

    fn drain_replies(&mut self) {
        loop {
            match self.reply_rx.try_recv() {
                Ok(reply) => self.apply_reply(reply),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.in_flight = false;
                    self.status.alive = false;
                    break;
                }
            }
        }
    }

    fn flush_pending(&mut self) {
        if self.in_flight || !self.status.alive {
            return;
        }
        let Some(obs) = self.pending_obs.take() else {
            return;
        };
        let Some(tx) = self.cmd_tx.as_ref() else {
            self.status.alive = false;
            return;
        };
        match tx.try_send(WorkerCmd::Observe(obs)) {
            Ok(()) => {
                self.in_flight = true;
            }
            Err(TrySendError::Full(WorkerCmd::Observe(obs))) => {
                self.pending_obs = Some(obs);
            }
            Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => {
                self.status.alive = false;
            }
        }
    }

    fn submit(&mut self, obs: TickObservation) {
        self.drain_replies();
        if !self.status.alive {
            return;
        }
        self.pending_obs = Some(obs);
        self.flush_pending();
    }

    fn poll(&mut self, max_wait: Duration) -> (TankInput, Option<String>) {
        self.drain_replies();
        if self.in_flight && !max_wait.is_zero() {
            match self.reply_rx.recv_timeout(max_wait) {
                Ok(reply) => self.apply_reply(reply),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.in_flight = false;
                    self.status.alive = false;
                }
            }
            self.drain_replies();
        }
        self.flush_pending();
        (self.status.input, self.status.thought.clone())
    }

    fn send_end(&mut self, scores: &[u64]) {
        if let Some(tx) = self.cmd_tx.as_ref() {
            let _ = tx.try_send(WorkerCmd::End(scores.to_vec()));
        }
    }

    fn close_channel(&mut self) {
        self.pending_obs = None;
        self.cmd_tx.take();
    }

    fn join(&mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Manages dedicated background worker threads for external `cmd:<COMMAND>` subprocess bots.
///
/// Submitting observations and polling actions in GUI mode (`poll_action`) never blocks the
/// 60/90/120 Hz render loop.
pub struct AsyncBotPool {
    slots: Vec<Option<SlotWorker>>,
    timeout: Duration,
}

impl AsyncBotPool {
    pub fn new(slot_count: usize, timeout: Duration) -> Self {
        let mut slots = Vec::with_capacity(slot_count);
        for _ in 0..slot_count {
            slots.push(None);
        }
        Self {
            slots,
            timeout: timeout.max(Duration::from_millis(1)),
        }
    }

    pub fn from_specs(specs: &[DesktopBotSpec], timeout: Duration) -> Result<Self, String> {
        let mut pool = Self::new(specs.len(), timeout);
        for (slot, spec) in specs.iter().enumerate() {
            if let Some(cmd) = spec.command() {
                pool.spawn_slot(slot, cmd)?;
            } else if let Some(kind) = spec.embedded_kind() {
                pool.spawn_embedded_slot(slot, kind)?;
            }
        }
        Ok(pool)
    }

    pub fn spawn_slot(&mut self, slot: usize, command: &str) -> Result<(), String> {
        if slot >= self.slots.len() {
            self.slots.resize_with(slot + 1, || None);
        }
        if let Some(mut old) = self.slots[slot].take() {
            old.close_channel();
            old.join();
        }
        let worker = SlotWorker::spawn(slot, command, self.timeout)?;
        self.slots[slot] = Some(worker);
        Ok(())
    }

    pub fn spawn_embedded_slot(&mut self, slot: usize, kind: EmbeddedBotKind) -> Result<(), String> {
        if slot >= self.slots.len() {
            self.slots.resize_with(slot + 1, || None);
        }
        if let Some(mut old) = self.slots[slot].take() {
            old.close_channel();
            old.join();
        }
        let worker = SlotWorker::spawn_embedded(slot, kind, self.timeout)?;
        self.slots[slot] = Some(worker);
        Ok(())
    }

    pub fn has_slot(&self, slot: usize) -> bool {
        self.slots.get(slot).and_then(Option::as_ref).is_some()
    }

    /// Submits a `TickObservation` to `slot` without ever blocking.
    pub fn submit_observation(&mut self, slot: usize, obs: TickObservation) {
        if let Some(worker) = self.slots.get_mut(slot).and_then(Option::as_mut) {
            worker.submit(obs);
        }
    }

    /// Builds a Pure-4399 v4.0 `TickObservation` via `tank_arena::build_tick_observation` and
    /// submits it to `slot` without blocking.
    pub fn submit_from_battle(
        &mut self,
        slot: usize,
        tank_id: TankId,
        battle: &Battle,
        full_snapshot: &RenderSnapshot,
        round_override: Option<u64>,
        max_bullets: usize,
    ) {
        if !self.has_slot(slot) {
            return;
        }
        let obs = build_tick_observation(battle, full_snapshot, tank_id, round_override, max_bullets);
        self.submit_observation(slot, obs);
    }

    /// Strictly non-blocking (`0ms` wait) action poll for GUI render loops (60/90/120 Hz).
    pub fn poll_action(&mut self, slot: usize) -> (TankInput, Option<String>) {
        self.poll_action_wait(slot, Duration::ZERO)
    }

    /// Polls `slot` with an optional bounded wait (useful in headless or unit test mode).
    pub fn poll_action_wait(
        &mut self,
        slot: usize,
        max_wait: Duration,
    ) -> (TankInput, Option<String>) {
        match self.slots.get_mut(slot).and_then(Option::as_mut) {
            Some(worker) => worker.poll(max_wait),
            None => (TankInput::default(), None),
        }
    }

    #[allow(dead_code)]
    pub fn slot_status(&mut self, slot: usize) -> Option<BotSlotStatus> {
        let worker = self.slots.get_mut(slot).and_then(Option::as_mut)?;
        worker.drain_replies();
        worker.flush_pending();
        Some(worker.status.clone())
    }

    pub fn send_end_all(&mut self, scores: &[u64]) {
        for worker in self.slots.iter_mut().flatten() {
            worker.send_end(scores);
        }
    }

    pub fn shutdown_all(&mut self) {
        for worker in self.slots.iter_mut().flatten() {
            worker.close_channel();
        }
        for worker in self.slots.iter_mut().flatten() {
            worker.join();
        }
        for slot in &mut self.slots {
            *slot = None;
        }
    }
}

impl Drop for AsyncBotPool {
    fn drop(&mut self) {
        self.shutdown_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use tank_core::{Battle, BattleSettings};

    fn python_cmd() -> Option<&'static str> {
        for candidate in ["python", "python3", "py"] {
            if std::process::Command::new(candidate)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
            {
                return Some(candidate);
            }
        }
        None
    }

    #[test]
    fn desktop_bot_spec_parses_all_variants() {
        assert_eq!(DesktopBotSpec::parse("human").unwrap(), DesktopBotSpec::Human);
        assert_eq!(
            DesktopBotSpec::parse("laika").unwrap(),
            DesktopBotSpec::Arena(BotSpec::Laika)
        );
        assert_eq!(
            DesktopBotSpec::parse("dummy").unwrap(),
            DesktopBotSpec::Arena(BotSpec::Dummy)
        );
        assert_eq!(
            DesktopBotSpec::parse("cmd:python bot.py").unwrap(),
            DesktopBotSpec::Arena(BotSpec::Command("python bot.py".to_string()))
        );
        assert!(DesktopBotSpec::parse("invalid_bot").is_err());
        assert!(DesktopBotSpec::parse("cmd:").is_err());
    }

    #[test]
    fn async_bot_pool_python_subprocess_non_blocking_submit_poll_and_drop() {
        let Some(py) = python_cmd() else {
            panic!("python interpreter is required for AsyncBotPool subprocess test");
        };
        let script = "import sys,json\nfor line in sys.stdin:\n msg=json.loads(line)\n if msg.get('type')=='end': break\n t=msg.get('tick',0)\n print(json.dumps({'forward':True,'fire':True,'thought':'tick-'+str(t)}),flush=True)";
        let cmd = format!("{py} -u -c \"{script}\"");

        let battle = Battle::new_random_round(2, BattleSettings::default(), None, 4399).unwrap();
        let snap = battle.snapshot();

        let mut pool = AsyncBotPool::new(2, Duration::from_millis(2000));
        pool.spawn_slot(0, &cmd).expect("spawn python bot");
        assert!(pool.has_slot(0));
        assert!(!pool.has_slot(1));

        // Submit tick observation; non-blocking poll returns immediately without hanging.
        pool.submit_from_battle(0, 0, &battle, &snap, Some(1), 5);
        let t0 = Instant::now();
        let _ = pool.poll_action(0);
        assert!(
            t0.elapsed() < Duration::from_millis(50),
            "poll_action must never block"
        );

        // Wait up to 3s for Python interpreter startup + first JSON reply.
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut got_input = TankInput::default();
        let mut got_thought = None;
        while Instant::now() < deadline {
            let (inp, thought) = pool.poll_action_wait(0, Duration::from_millis(25));
            if inp.forward && inp.fire && thought.is_some() {
                got_input = inp;
                got_thought = thought;
                break;
            }
        }
        assert!(got_input.forward && got_input.fire);
        assert_eq!(got_thought.as_deref(), Some("tick-0"));
        let status = pool.slot_status(0).expect("slot 0 status");
        assert!(status.alive);
        assert!(status.completed_ticks >= 1);

        pool.send_end_all(&[1, 0]);
        drop(pool);
    }
}
