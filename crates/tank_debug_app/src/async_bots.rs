//! 交互式 GUI 专用的异步外部 Bot 工作池：
//! 将 `SubprocessBot` 子进程 I/O 与共享超时等待移至独立后台线程，
//! 确保 120Hz `minifb` 主循环零阻塞，并以「最新帧覆盖」避免慢速 Bot 引起延迟雪崩。

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use tank_arena::subprocess::{decide_batch_with_pings, SubprocessBot};
use tank_core::{RenderSnapshot, TankId, TankInput, TeamPing, MAX_TANKS};

struct StepJob {
    generation: u64,
    round_number: u64,
    tick: u64,
    snapshot: RenderSnapshot,
    pings: Vec<TeamPing>,
    alive_mask: u16,
}

enum BotJob {
    ResetRound { generation: u64 },
    Step(StepJob),
    Shutdown,
}

#[derive(Debug)]
struct BotBatchResult {
    generation: u64,
    #[allow(dead_code)]
    round_number: u64,
    #[allow(dead_code)]
    tick: u64,
    inputs: Vec<Option<TankInput>>,
    pings: Vec<(TankId, TeamPing)>,
    thoughts: Vec<(TankId, String)>,
    elapsed_ms: f32,
}

/// 主线程调用 [`AsyncBotPool::poll_results`] 时无阻塞回收的增量产出。
#[derive(Clone, Debug, Default)]
pub struct PollOutcome {
    #[allow(dead_code)]
    pub batches_received: usize,
    #[allow(dead_code)]
    pub last_tick: Option<u64>,
    pub pings: Vec<(TankId, TeamPing)>,
    pub thoughts: Vec<(TankId, String)>,
    #[allow(dead_code)]
    pub worker_ms: f32,
}

struct WorkerHandle {
    job_tx: Sender<BotJob>,
    result_rx: Receiver<BotBatchResult>,
    handle: JoinHandle<()>,
}

/// 异步外部 Bot 池：所有 `SubprocessBot` 归属后台工作线程 `async-bot-pool`，
/// 主线程仅通过非阻塞 `mpsc` 通道投递最新快照与回收决策结果。
pub struct AsyncBotPool {
    worker: Option<WorkerHandle>,
    slot_mask: u16,
    latest_inputs: [TankInput; MAX_TANKS],
    current_round: u64,
    generation: u64,
    last_submitted: Option<(u64, u64)>,
    last_worker_ms: f32,
}

impl AsyncBotPool {
    /// 创建一个不包含任何外部 Bot 的空池（不启动后台线程）。
    pub fn empty() -> Self {
        Self {
            worker: None,
            slot_mask: 0,
            latest_inputs: [TankInput::default(); MAX_TANKS],
            current_round: 0,
            generation: 0,
            last_submitted: None,
            last_worker_ms: 0.0,
        }
    }

    /// 接管一批外部 `SubprocessBot` 并启动后台工作线程；若全部席位为 `None`，则不启动线程。
    pub fn new(bots: Vec<Option<SubprocessBot>>, timeout_ms: u64) -> Self {
        let mut slot_mask = 0u16;
        for (slot, bot) in bots.iter().enumerate().take(MAX_TANKS) {
            if bot.is_some() {
                slot_mask |= 1u16 << slot;
            }
        }
        if slot_mask == 0 {
            return Self::empty();
        }
        let (job_tx, job_rx) = mpsc::channel::<BotJob>();
        let (result_tx, result_rx) = mpsc::channel::<BotBatchResult>();
        let budget_ms = timeout_ms.max(1);
        let handle = thread::Builder::new()
            .name("async-bot-pool".to_string())
            .spawn(move || worker_loop(bots, budget_ms, job_rx, result_tx))
            .expect("failed to spawn async-bot-pool worker thread");

        Self {
            worker: Some(WorkerHandle {
                job_tx,
                result_rx,
                handle,
            }),
            slot_mask,
            latest_inputs: [TankInput::default(); MAX_TANKS],
            current_round: 0,
            generation: 0,
            last_submitted: None,
            last_worker_ms: 0.0,
        }
    }

    /// 是否托管了至少一个外部 `SubprocessBot`。
    pub fn has_any(&self) -> bool {
        self.slot_mask != 0
    }

    /// 指定席位是否由外部 `SubprocessBot` 控制。
    pub fn has_bot(&self, slot: TankId) -> bool {
        slot < MAX_TANKS && (self.slot_mask & (1u16 << slot)) != 0
    }

    /// 立即返回指定席位的最新可用动作（若后台仍在计算，平滑保持上一帧动作，零阻塞）。
    pub fn latest_input(&self, slot: TankId) -> TankInput {
        self.latest_inputs.get(slot).copied().unwrap_or_default()
    }

    /// 最近一次后台批量推理耗时（毫秒）。
    #[allow(dead_code)]
    pub fn last_worker_ms(&self) -> f32 {
        self.last_worker_ms
    }

    /// 通知回合重置：立即清空缓存动作并递增代际号，自动丢弃旧回合在途结果与积压任务。
    pub fn reset_round(&mut self, round_number: u64) {
        self.latest_inputs = [TankInput::default(); MAX_TANKS];
        self.current_round = round_number;
        self.generation = self.generation.wrapping_add(1);
        self.last_submitted = None;
        if let Some(worker) = self.worker.as_ref() {
            let _ = worker.job_tx.send(BotJob::ResetRound {
                generation: self.generation,
            });
        }
    }

    /// 非阻塞投递当前逻辑帧快照给后台线程（同一 `(round, tick)` 去重）。
    pub fn submit_tick(&mut self, snapshot: &RenderSnapshot, pings: &[TeamPing]) -> bool {
        if self.worker.is_none() {
            return false;
        }
        let round_number = snapshot.round_number();
        let tick = snapshot.tick();
        if self.last_submitted == Some((round_number, tick)) {
            return false;
        }
        if self.current_round != 0 && round_number != self.current_round {
            self.reset_round(round_number);
        } else if self.current_round == 0 {
            self.current_round = round_number;
        }
        let mut alive_mask = 0u16;
        for (slot, tank) in snapshot.tanks().iter().enumerate().take(MAX_TANKS) {
            if tank.alive {
                alive_mask |= 1u16 << slot;
            }
        }
        let Some(worker) = self.worker.as_ref() else {
            return false;
        };
        let sent = worker
            .job_tx
            .send(BotJob::Step(StepJob {
                generation: self.generation,
                round_number,
                tick,
                snapshot: snapshot.clone(),
                pings: pings.to_vec(),
                alive_mask,
            }))
            .is_ok();
        if sent {
            self.last_submitted = Some((round_number, tick));
        }
        sent
    }

    /// 非阻塞回收后台已完成的批次结果，更新 `latest_inputs` 并返回新到达的队内信号与思考弹幕。
    pub fn poll_results(&mut self) -> PollOutcome {
        let mut out = PollOutcome {
            worker_ms: self.last_worker_ms,
            ..PollOutcome::default()
        };
        let Some(worker) = self.worker.as_ref() else {
            return out;
        };
        while let Ok(batch) = worker.result_rx.try_recv() {
            if batch.generation != self.generation {
                continue;
            }
            for (slot, inp_opt) in batch.inputs.iter().enumerate().take(MAX_TANKS) {
                if let Some(inp) = *inp_opt {
                    self.latest_inputs[slot] = inp;
                }
            }
            out.pings.extend(batch.pings);
            out.thoughts.extend(batch.thoughts);
            self.last_worker_ms = batch.elapsed_ms;
            out.worker_ms = batch.elapsed_ms;
            out.last_tick = Some(batch.tick);
            out.batches_received += 1;
        }
        out
    }
}

impl Drop for AsyncBotPool {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.job_tx.send(BotJob::Shutdown);
            drop(worker.job_tx);
            let _ = worker.handle.join();
        }
    }
}

fn absorb_job(
    job: BotJob,
    pending_reset_gen: &mut Option<u64>,
    pending_step: &mut Option<StepJob>,
) -> bool {
    match job {
        BotJob::Shutdown => true,
        BotJob::ResetRound { generation } => {
            *pending_reset_gen = Some(generation);
            if pending_step
                .as_ref()
                .is_some_and(|s| s.generation != generation)
            {
                *pending_step = None;
            }
            false
        }
        BotJob::Step(step) => {
            // 最新帧覆盖：若后台仍在处理上一帧，丢弃队列中陈旧的待执行帧，防止延迟雪崩。
            if pending_reset_gen.is_none_or(|g| step.generation == g) {
                *pending_step = Some(step);
            }
            false
        }
    }
}

fn worker_loop(
    mut bots: Vec<Option<SubprocessBot>>,
    timeout_ms: u64,
    job_rx: Receiver<BotJob>,
    result_tx: Sender<BotBatchResult>,
) {
    let mut current_gen = 0u64;
    loop {
        let first = match job_rx.recv() {
            Ok(job) => job,
            Err(_) => break,
        };
        let mut pending_reset_gen: Option<u64> = None;
        let mut pending_step: Option<StepJob> = None;
        let mut shutdown = absorb_job(first, &mut pending_reset_gen, &mut pending_step);
        while !shutdown {
            match job_rx.try_recv() {
                Ok(next) => {
                    shutdown = absorb_job(next, &mut pending_reset_gen, &mut pending_step);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    shutdown = true;
                    break;
                }
            }
        }

        if shutdown {
            break;
        }

        if let Some(gen) = pending_reset_gen {
            current_gen = gen;
        }

        let Some(step) = pending_step else {
            continue;
        };
        if step.generation != current_gen {
            continue;
        }

        let t0 = Instant::now();
        let mut inputs =
            decide_batch_with_pings(&mut bots, &step.snapshot, timeout_ms, &step.pings);
        let mut pings = Vec::new();
        let mut thoughts = Vec::new();
        for (slot, bot_opt) in bots.iter_mut().enumerate() {
            let Some(bot) = bot_opt.as_mut() else {
                continue;
            };
            if slot < MAX_TANKS && (step.alive_mask & (1u16 << slot)) == 0 {
                if let Some(entry) = inputs.get_mut(slot) {
                    *entry = Some(TankInput::default());
                }
            }
            if let Some(ping) = bot.take_pending_ping(&step.snapshot) {
                pings.push((slot, ping));
            }
            if let Some(thought) = bot.take_pending_thought() {
                if !thought.is_empty() {
                    thoughts.push((slot, thought));
                }
            }
        }
        let elapsed_ms = t0.elapsed().as_secs_f32() * 1000.0;

        if result_tx
            .send(BotBatchResult {
                generation: step.generation,
                round_number: step.round_number,
                tick: step.tick,
                inputs,
                pings,
                thoughts,
                elapsed_ms,
            })
            .is_err()
        {
            break;
        }
    }
    // 显式释放所有子进程（触发 SubprocessBot::drop -> kill + wait，确保无僵尸进程）。
    drop(bots);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::Duration;
    use tank_core::{Battle, BattleOptions, MazeOptions, TeamPingKind};

    fn find_python() -> Option<&'static str> {
        for cand in ["python", "python3", "py"] {
            if Command::new(cand)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
            {
                return Some(cand);
            }
        }
        None
    }

    fn base64_encode(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        for chunk in input.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = if chunk.len() > 1 {
                u32::from(chunk[1])
            } else {
                0
            };
            let b2 = if chunk.len() > 2 {
                u32::from(chunk[2])
            } else {
                0
            };
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            if chunk.len() > 1 {
                out.push(TABLE[((n >> 6) & 63) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(TABLE[(n & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    /// 构造一个单行无空白字符的 Python 外部 Bot 启动命令（兼容 `SubprocessBot::spawn` 的空白分词），
    /// 每帧休眠 `sleep_ms` 毫秒后输出包含动作、队内战术信号与思考弹幕的 JSON 响应。
    fn slow_python_bot_cmd(python: &str, sleep_ms: u64) -> String {
        let script = r#"import sys, json, time
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    if msg.get("type") == "tick":
        time.sleep(__SLEEP_MS__ / 1000.0)
        t = msg.get("tick", 0)
        out = {
            "tick": t,
            "forward": True,
            "fire": (t % 2 == 0),
            "ping": {"kind": "hold_line", "x": 120.0, "y": 80.0},
            "thought": f"Flanking T{t}",
        }
        sys.stdout.write(json.dumps(out) + "\n")
        sys.stdout.flush()
"#
        .replace("__SLEEP_MS__", &sleep_ms.to_string());
        let b64 = base64_encode(script.as_bytes());
        format!("{python} -u -c exec(__import__('base64').b64decode('{b64}').decode())")
    }

    fn make_team_battle(seed: u64) -> Battle {
        let mut opts = BattleOptions::arena(2);
        opts.teams[0] = Some(1);
        opts.teams[1] = Some(2);
        Battle::new_random_round_with_options(2, opts, Some(MazeOptions::for_arena(2)), seed)
            .expect("create arena battle")
    }

    #[test]
    fn empty_pool_has_zero_overhead_and_no_worker() {
        let mut pool = AsyncBotPool::empty();
        assert!(!pool.has_any());
        assert!(!pool.has_bot(0));
        let battle = make_team_battle(7);
        let snap = battle.snapshot();
        assert!(!pool.submit_tick(&snap, &[]));
        let polled = pool.poll_results();
        assert_eq!(polled.batches_received, 0);
        assert_eq!(pool.latest_input(0), TankInput::default());

        let mut none_pool = AsyncBotPool::new(vec![None, None], 25);
        assert!(!none_pool.has_any());
        assert!(!none_pool.submit_tick(&snap, &[]));
    }

    #[test]
    fn slow_30ms_subprocess_never_blocks_main_thread_and_delivers_results() {
        let Some(py) = find_python() else {
            eprintln!("skipping python subprocess test: python not found in PATH");
            return;
        };
        let cmd = slow_python_bot_cmd(py, 30);
        let bot = SubprocessBot::spawn("SlowMock", 0, &cmd, 500, 0)
            .expect("spawn slow mock python bot");
        let mut pool = AsyncBotPool::new(vec![Some(bot), None], 500);
        assert!(pool.has_any());
        assert!(pool.has_bot(0));
        assert!(!pool.has_bot(1));

        let mut battle = make_team_battle(42);
        // 预热首帧（Python 解释器冷启动），同时验证即使在冷启动期间主线程也严格非阻塞。
        let snap0 = battle.snapshot();
        let t_submit0 = Instant::now();
        assert!(pool.submit_tick(&snap0, &[]));
        let poll0 = pool.poll_results();
        let call0_ms = t_submit0.elapsed().as_secs_f64() * 1000.0;
        assert!(
            call0_ms < 2.0,
            "cold-start submit_tick + poll_results stalled main thread: {call0_ms:.3} ms"
        );
        // 后台仍在休眠/冷启动，立即可读平滑默认输入
        assert_eq!(poll0.batches_received, 0);
        assert_eq!(pool.latest_input(0), TankInput::default());

        // 轮询等待首帧结果到达（不阻塞任何单次 poll_results 调用）
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut got_first = None;
        while Instant::now() < deadline {
            let p_t0 = Instant::now();
            let res = pool.poll_results();
            let p_ms = p_t0.elapsed().as_secs_f64() * 1000.0;
            assert!(p_ms < 2.0, "poll_results took {p_ms:.3} ms");
            if res.batches_received > 0 {
                got_first = Some(res);
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let first = got_first.expect("first async bot result should arrive cleanly");
        assert!(pool.latest_input(0).forward);
        assert!(pool.latest_input(0).fire);
        assert!(
            first.worker_ms >= 20.0,
            "expected worker_ms >= 20ms for 30ms sleep, got {:.2}ms",
            first.worker_ms
        );
        assert_eq!(first.pings.len(), 1);
        assert_eq!(first.pings[0].0, 0);
        assert_eq!(first.pings[0].1.kind, TeamPingKind::HoldLine);
        assert_eq!(first.thoughts.len(), 1);
        assert_eq!(first.thoughts[0].0, 0);
        assert_eq!(first.thoughts[0].1, "Flanking T0");

        // 稳态测试：推进一帧，连续测算 submit_tick + poll_results 主线程耗时
        battle.step(&[pool.latest_input(0), TankInput::default()]).unwrap();
        let snap1 = battle.snapshot();
        let t_steady = Instant::now();
        assert!(pool.submit_tick(&snap1, &[]));
        let immediate = pool.poll_results();
        let steady_ms = t_steady.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "[async_bots bench] main-thread submit_tick+poll_results = {:.4} ms (worker sleeping 30ms)",
            steady_ms
        );
        assert!(
            steady_ms < 2.0,
            "steady submit_tick + poll_results exceeded 2ms budget: {steady_ms:.3} ms"
        );
        assert_eq!(immediate.batches_received, 0);
        // 在子进程计算新帧期间，平滑保持上一帧动作
        assert!(pool.latest_input(0).forward);

        let deadline2 = Instant::now() + Duration::from_secs(3);
        let mut got_second = None;
        while Instant::now() < deadline2 {
            let res = pool.poll_results();
            if res.batches_received > 0 {
                got_second = Some(res);
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let second = got_second.expect("second async bot result should arrive");
        assert_eq!(second.last_tick, Some(1));
        assert!(pool.latest_input(0).forward);
        assert!(!pool.latest_input(0).fire);
        assert_eq!(second.thoughts[0].1, "Flanking T1");
    }

    #[test]
    fn latest_wins_queue_drops_stale_ticks_and_round_reset_shutdown_is_clean() {
        let Some(py) = find_python() else {
            eprintln!("skipping python subprocess test: python not found in PATH");
            return;
        };
        let cmd = slow_python_bot_cmd(py, 30);
        let bot = SubprocessBot::spawn("SlowQueue", 0, &cmd, 500, 0)
            .expect("spawn slow queue python bot");
        let mut pool = AsyncBotPool::new(vec![Some(bot), None], 500);
        let mut battle = make_team_battle(99);

        // 先预热一帧确保进程已启动
        let s0 = battle.snapshot();
        pool.submit_tick(&s0, &[]);
        let warm_deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < warm_deadline {
            if pool.poll_results().batches_received > 0 {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }

        // 连续快速投递 6 帧（模拟后台 30ms 忙碌期间主线程高速推进）
        let burst_t0 = Instant::now();
        let mut last_tick = 0u64;
        for _ in 0..6 {
            battle.step(&[TankInput::default(), TankInput::default()]).unwrap();
            let snap = battle.snapshot();
            last_tick = snap.tick();
            assert!(pool.submit_tick(&snap, &[]));
        }
        let burst_ms = burst_t0.elapsed().as_secs_f64() * 1000.0;
        assert!(
            burst_ms < 5.0,
            "6x submit_tick burst should be non-blocking, took {burst_ms:.3} ms"
        );

        // 等待后台跳帧追赶到最新 tick（应远少于 6 批次）
        let mut total_batches = 0usize;
        let mut latest_seen_tick = 0u64;
        let catchup_deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < catchup_deadline {
            let res = pool.poll_results();
            total_batches += res.batches_received;
            if let Some(tk) = res.last_tick {
                latest_seen_tick = tk;
                if tk == last_tick {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            latest_seen_tick, last_tick,
            "worker should catch up directly to latest tick"
        );
        assert!(
            total_batches < 6,
            "latest-wins queue should drop stale intermediate ticks (got {total_batches} batches for 6 ticks)"
        );

        // 测试回合重置：旧输入立即清零，且旧代际在途结果被丢弃
        assert!(pool.latest_input(0).forward);
        battle.restart_round().unwrap();
        let new_round = battle.round_number();
        pool.reset_round(new_round);
        assert_eq!(pool.latest_input(0), TankInput::default());

        let new_snap = battle.snapshot();
        assert!(pool.submit_tick(&new_snap, &[]));
        let reset_deadline = Instant::now() + Duration::from_secs(3);
        let mut got_new_round = false;
        while Instant::now() < reset_deadline {
            let res = pool.poll_results();
            if res.batches_received > 0 {
                got_new_round = true;
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(got_new_round, "new round should receive fresh bot actions");
        assert!(pool.latest_input(0).forward);

        // 测试 Drop 优雅停机（无挂起、无僵尸线程/子进程）
        let drop_t0 = Instant::now();
        drop(pool);
        let drop_ms = drop_t0.elapsed().as_secs_f64() * 1000.0;
        assert!(
            drop_ms < 1000.0,
            "AsyncBotPool::drop should join and terminate cleanly, took {drop_ms:.1} ms"
        );
    }
}
