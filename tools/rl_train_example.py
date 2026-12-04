#!/usr/bin/env python3
"""
TankTrouble RL Training Bridge Example (`tank_rl bridge` -> PolicyWeights JSON).

Drives the high-speed Rust `tank_rl bridge` subprocess over stdin/stdout JSON-lines:
- If PyTorch (`torch`) is installed, runs a compact PPO actor-critic training loop
  and exports a `PolicyWeights` JSON directly loadable by `tank_rl` and
  `tools/sample_bots/neural_policy_bot.py`.
- If `torch` is NOT installed, falls back automatically to a zero-dependency
  pure-Python antithetic Evolution Strategies loop over `tank_rl bridge`.

Example:
    python tools/rl_train_example.py --steps 120 --envs 8 --out tools/sample_bots/trained_weights.json
"""

from __future__ import annotations

import argparse
import json
import math
from operator import mul
from pathlib import Path
import random
import subprocess
import sys
import time
from typing import Any

RL_FEAT_DIM = 128
RL_ACTION_COUNT = 18


def find_default_rl_bin() -> Path | None:
    repo_root = Path(__file__).resolve().parent.parent
    candidates = [
        repo_root / "target" / "debug" / "tank_rl.exe",
        repo_root / "target" / "debug" / "tank_rl",
        repo_root / "target" / "release" / "tank_rl.exe",
        repo_root / "target" / "release" / "tank_rl",
    ]
    for path in candidates:
        if path.is_file():
            return path
    return None


class TankRlBridge:
    """Line-delimited JSON IPC client for `tank_rl bridge`."""

    def __init__(
        self,
        rl_bin: Path,
        envs: int,
        threads: int,
        opponent: str,
        seed: int,
    ) -> None:
        cmd = [
            str(rl_bin),
            "bridge",
            "--envs",
            str(envs),
            "--threads",
            str(threads),
            "--opponent",
            opponent,
            "--seed",
            str(seed),
        ]
        self.envs = envs
        self.proc = subprocess.Popen(
            cmd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=sys.stderr,
            text=True,
            bufsize=1,
        )

    def _request(self, payload: dict[str, Any]) -> dict[str, Any]:
        if self.proc.stdin is None or self.proc.stdout is None:
            raise RuntimeError("bridge stdio pipes are closed")
        self.proc.stdin.write(json.dumps(payload, separators=(",", ":")) + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        if not line:
            code = self.proc.poll()
            raise RuntimeError(f"tank_rl bridge closed stdout unexpectedly (exit={code})")
        resp = json.loads(line)
        if "error" in resp:
            raise RuntimeError(f"tank_rl bridge error: {resp['error']}")
        return resp

    def reset(self) -> list[list[float]]:
        resp = self._request({"cmd": "reset"})
        return resp["obs"]

    def step(self, actions: list[int]) -> dict[str, Any]:
        return self._request({"cmd": "step", "actions": actions})

    def close(self) -> None:
        if self.proc.poll() is None:
            try:
                self._request({"cmd": "quit"})
            except Exception:
                pass
            try:
                self.proc.wait(timeout=3.0)
            except subprocess.TimeoutExpired:
                self.proc.terminate()
                self.proc.wait(timeout=2.0)


def save_policy_weights(
    out_path: Path,
    *,
    name: str,
    hidden_dim: int,
    w1: list[float],
    b1: list[float],
    w2: list[float],
    b2: list[float],
    training_steps: int,
    eval_win_rate: float,
) -> None:
    out_path.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "version": 1,
        "name": name,
        "input_dim": RL_FEAT_DIM,
        "hidden_dim": hidden_dim,
        "output_dim": RL_ACTION_COUNT,
        "w1": [round(float(v), 5) for v in w1],
        "b1": [round(float(v), 5) for v in b1],
        "w2": [round(float(v), 5) for v in w2],
        "b2": [round(float(v), 5) for v in b2],
        "training_steps": int(training_steps),
        "eval_win_rate": round(float(max(0.0, min(1.0, eval_win_rate))), 4),
    }
    out_path.write_text(json.dumps(payload, separators=(",", ":")), encoding="utf-8")


# ---------------------------------------------------------------------------
# Pure-Python 3 fallback trainer (zero third-party dependencies)
# ---------------------------------------------------------------------------


def _centered_ranks(values: list[float]) -> list[float]:
    n = len(values)
    if n <= 1:
        return [0.0] * n
    order = sorted(range(n), key=lambda idx: values[idx])
    ranks = [0.0] * n
    i = 0
    while i < n:
        j = i + 1
        vi = values[order[i]]
        while j < n and abs(values[order[j]] - vi) <= 1e-12:
            j += 1
        avg = 0.5 * (i + j - 1)
        for k in range(i, j):
            ranks[order[k]] = avg
        i = j
    denom = float(n - 1)
    centered = [(r / denom) - 0.5 for r in ranks]
    mean = sum(centered) / n
    var = sum((r - mean) ** 2 for r in centered) / n
    std = math.sqrt(var)
    if std <= 1e-8:
        return [0.0] * n
    return [(r - mean) / std for r in centered]


def _select_actions_flat(
    params: list[float], hidden: int, obs_batch: list[list[float]]
) -> list[int]:
    n_w1 = hidden * RL_FEAT_DIM
    n_b1 = hidden
    n_w2 = RL_ACTION_COUNT * hidden

    w1_rows = [params[r * RL_FEAT_DIM : (r + 1) * RL_FEAT_DIM] for r in range(hidden)]
    b1 = params[n_w1 : n_w1 + n_b1]
    w2_base = n_w1 + n_b1
    w2_rows = [
        params[w2_base + r * hidden : w2_base + (r + 1) * hidden]
        for r in range(RL_ACTION_COUNT)
    ]
    b2 = params[w2_base + n_w2 : w2_base + n_w2 + RL_ACTION_COUNT]

    tanh = math.tanh
    actions: list[int] = []
    for obs in obs_batch:
        h = [tanh(sum(map(mul, w1_rows[r], obs)) + b1[r]) for r in range(hidden)]
        best_a = 0
        best_v = -1e30
        for a in range(RL_ACTION_COUNT):
            v = sum(map(mul, w2_rows[a], h)) + b2[a]
            if v > best_v:
                best_v = v
                best_a = a
        actions.append(best_a)
    return actions


def _eval_pure_python_candidate(
    bridge: TankRlBridge, params: list[float], hidden: int, rollout_steps: int
) -> tuple[float, int, int, int, int]:
    obs = bridge.reset()
    total_reward = 0.0
    total_kills = 0
    total_wins = 0
    total_deaths = 0
    total_dones = 0
    for _ in range(rollout_steps):
        actions = _select_actions_flat(params, hidden, obs)
        batch = bridge.step(actions)
        obs = batch["obs"]
        total_reward += sum(batch["rewards"])
        total_kills += int(batch.get("kills", 0))
        total_wins += int(batch.get("wins", 0))
        total_deaths += int(batch.get("deaths", 0))
        total_dones += sum(1 for d in batch.get("dones", ()) if d)
    mean_reward = total_reward / max(1, bridge.envs)
    return mean_reward, total_kills, total_wins, total_deaths, total_dones


def train_pure_python(args: argparse.Namespace, bridge: TankRlBridge) -> None:
    rng = random.Random(args.seed)
    hidden = args.hidden
    n_w1 = hidden * RL_FEAT_DIM
    n_b1 = hidden
    n_w2 = RL_ACTION_COUNT * hidden
    n_b2 = RL_ACTION_COUNT
    param_count = n_w1 + n_b1 + n_w2 + n_b2

    scale1 = 1.0 / math.sqrt(RL_FEAT_DIM)
    scale2 = 1.0 / math.sqrt(hidden)
    base = (
        [rng.gauss(0.0, scale1) for _ in range(n_w1)]
        + [0.0] * n_b1
        + [rng.gauss(0.0, scale2) for _ in range(n_w2)]
        + [0.0] * n_b2
    )

    rollout_steps = max(4, min(20, args.steps // 4 if args.steps >= 16 else args.steps))
    pop_pairs = max(2, min(4, max(1, args.steps // (rollout_steps * 2))))
    lr = args.lr if args.lr is not None else 0.05
    sigma = args.sigma

    best_params = list(base)
    best_reward = -1e30
    best_win_rate = 0.0
    total_bridge_steps = 0
    total_env_steps = 0
    generation = 0
    t0 = time.perf_counter()

    print(
        f"[pure-python ES] envs={args.envs} hidden={hidden} target_steps={args.steps} "
        f"rollout={rollout_steps} pop_pairs={pop_pairs} sigma={sigma} lr={lr}",
        flush=True,
    )

    while total_bridge_steps < args.steps:
        generation += 1
        noises: list[list[float]] = []
        returns: list[float] = []
        gen_kills = 0
        gen_wins = 0
        gen_dones = 0

        for _ in range(pop_pairs):
            remaining = args.steps - total_bridge_steps
            if remaining <= 0:
                break
            steps_each = max(1, min(rollout_steps, remaining // 2 or 1))
            eps = [rng.gauss(0.0, 1.0) for _ in range(param_count)]
            cand_pos = [b + sigma * e for b, e in zip(base, eps)]
            cand_neg = [b - sigma * e for b, e in zip(base, eps)]

            r_pos, k_p, w_p, d_p, dn_p = _eval_pure_python_candidate(
                bridge, cand_pos, hidden, steps_each
            )
            total_bridge_steps += steps_each
            total_env_steps += steps_each * args.envs
            gen_kills += k_p
            gen_wins += w_p
            gen_dones += dn_p
            if r_pos > best_reward:
                best_reward = r_pos
                best_params = cand_pos
                denom = dn_p if dn_p > 0 else (w_p + d_p)
                best_win_rate = (w_p / denom) if denom > 0 else 0.0

            remaining = args.steps - total_bridge_steps
            if remaining > 0:
                steps_neg = max(1, min(steps_each, remaining))
                r_neg, k_n, w_n, d_n, dn_n = _eval_pure_python_candidate(
                    bridge, cand_neg, hidden, steps_neg
                )
                total_bridge_steps += steps_neg
                total_env_steps += steps_neg * args.envs
                gen_kills += k_n
                gen_wins += w_n
                gen_dones += dn_n
                if r_neg > best_reward:
                    best_reward = r_neg
                    best_params = cand_neg
                    denom = dn_n if dn_n > 0 else (w_n + d_n)
                    best_win_rate = (w_n / denom) if denom > 0 else 0.0
            else:
                r_neg = r_pos

            noises.append(eps)
            returns.extend((r_pos, r_neg))

        if not noises:
            break

        shaped = _centered_ranks(returns)
        inv_2p = 1.0 / (2.0 * len(noises))
        grad = [0.0] * param_count
        for idx, eps in enumerate(noises):
            coeff = (shaped[2 * idx] - shaped[2 * idx + 1]) * inv_2p
            if abs(coeff) <= 1e-12:
                continue
            for j in range(param_count):
                grad[j] += coeff * eps[j]

        for j in range(param_count):
            g = max(-5.0, min(5.0, grad[j]))
            base[j] += lr * g

        elapsed = time.perf_counter() - t0
        gen_mean = sum(returns) / len(returns)
        print(
            f"  gen {generation} | steps={total_bridge_steps}/{args.steps} "
            f"env_steps={total_env_steps} mean_r={gen_mean:.4f} best_r={best_reward:.4f} "
            f"kills={gen_kills} wins={gen_wins} elapsed={elapsed:.2f}s",
            flush=True,
        )

    w1 = best_params[:n_w1]
    b1 = best_params[n_w1 : n_w1 + n_b1]
    w2_base = n_w1 + n_b1
    w2 = best_params[w2_base : w2_base + n_w2]
    b2 = best_params[w2_base + n_w2 : w2_base + n_w2 + n_b2]

    out_path = Path(args.out)
    save_policy_weights(
        out_path,
        name="tank-py-es-policy",
        hidden_dim=hidden,
        w1=w1,
        b1=b1,
        w2=w2,
        b2=b2,
        training_steps=total_env_steps,
        eval_win_rate=best_win_rate,
    )
    print(
        f"[pure-python ES] done env_steps={total_env_steps} best_r={best_reward:.4f} "
        f"saved={out_path}",
        flush=True,
    )


# ---------------------------------------------------------------------------
# PyTorch PPO trainer (automatically enabled when `torch` is installed)
# ---------------------------------------------------------------------------


def train_pytorch(args: argparse.Namespace, bridge: TankRlBridge, torch: Any) -> None:
    import torch.nn as nn
    import torch.nn.functional as F
    from torch.distributions import Categorical

    torch.manual_seed(args.seed)
    hidden = args.hidden
    lr = args.lr if args.lr is not None else 3e-3
    gamma = 0.99
    clip_eps = 0.2
    rollout_len = max(8, min(32, args.steps))

    class ActorCritic(nn.Module):
        def __init__(self) -> None:
            super().__init__()
            self.fc1 = nn.Linear(RL_FEAT_DIM, hidden)
            self.fc2 = nn.Linear(hidden, RL_ACTION_COUNT)
            self.value = nn.Linear(hidden, 1)

        def forward(self, x: Any) -> tuple[Any, Any]:
            h = torch.tanh(self.fc1(x))
            return self.fc2(h), self.value(h).squeeze(-1)

    model = ActorCritic()
    optimizer = torch.optim.Adam(model.parameters(), lr=lr)

    obs = bridge.reset()
    total_bridge_steps = 0
    total_env_steps = 0
    total_wins = 0
    total_dones = 0
    total_kills = 0
    update_idx = 0
    t0 = time.perf_counter()

    print(
        f"[pytorch PPO] envs={args.envs} hidden={hidden} target_steps={args.steps} "
        f"rollout={rollout_len} lr={lr}",
        flush=True,
    )

    while total_bridge_steps < args.steps:
        update_idx += 1
        chunk = min(rollout_len, args.steps - total_bridge_steps)

        obs_buf = []
        act_buf = []
        logp_buf = []
        rew_buf = []
        done_buf = []
        val_buf = []

        for _ in range(chunk):
            obs_t = torch.tensor(obs, dtype=torch.float32)
            with torch.no_grad():
                logits, values = model(obs_t)
                dist = Categorical(logits=logits)
                actions_t = dist.sample()
                logp_t = dist.log_prob(actions_t)

            batch = bridge.step(actions_t.tolist())
            obs = batch["obs"]
            total_bridge_steps += 1
            total_env_steps += args.envs
            total_kills += int(batch.get("kills", 0))
            total_wins += int(batch.get("wins", 0))
            total_dones += sum(1 for d in batch.get("dones", ()) if d)

            obs_buf.append(obs_t)
            act_buf.append(actions_t)
            logp_buf.append(logp_t)
            rew_buf.append(torch.tensor(batch["rewards"], dtype=torch.float32))
            done_buf.append(
                torch.tensor(
                    [1.0 if d else 0.0 for d in batch["dones"]], dtype=torch.float32
                )
            )
            val_buf.append(values)

        with torch.no_grad():
            _, last_val = model(torch.tensor(obs, dtype=torch.float32))

        returns = []
        ret = last_val
        for r, d in zip(reversed(rew_buf), reversed(done_buf)):
            ret = r + gamma * ret * (1.0 - d)
            returns.append(ret)
        returns.reverse()

        b_obs = torch.cat(obs_buf, dim=0)
        b_act = torch.cat(act_buf, dim=0)
        b_old_logp = torch.cat(logp_buf, dim=0)
        b_ret = torch.cat(returns, dim=0)
        b_val = torch.cat(val_buf, dim=0)
        b_adv = b_ret - b_val
        b_adv = (b_adv - b_adv.mean()) / (b_adv.std() + 1e-8)

        for _ in range(3):
            logits, vals = model(b_obs)
            dist = Categorical(logits=logits)
            new_logp = dist.log_prob(b_act)
            ratio = (new_logp - b_old_logp).exp()
            surr1 = ratio * b_adv
            surr2 = torch.clamp(ratio, 1.0 - clip_eps, 1.0 + clip_eps) * b_adv
            policy_loss = -torch.min(surr1, surr2).mean()
            value_loss = F.mse_loss(vals, b_ret)
            entropy = dist.entropy().mean()
            loss = policy_loss + 0.5 * value_loss - 0.01 * entropy

            optimizer.zero_grad()
            loss.backward()
            nn.utils.clip_grad_norm_(model.parameters(), 0.5)
            optimizer.step()

        elapsed = time.perf_counter() - t0
        mean_r = torch.stack(rew_buf).sum(dim=0).mean().item()
        print(
            f"  upd {update_idx} | steps={total_bridge_steps}/{args.steps} "
            f"env_steps={total_env_steps} mean_r={mean_r:.4f} loss={loss.item():.4f} "
            f"kills={total_kills} wins={total_wins} elapsed={elapsed:.2f}s",
            flush=True,
        )

    win_rate = (total_wins / total_dones) if total_dones > 0 else 0.0
    out_path = Path(args.out)
    save_policy_weights(
        out_path,
        name="tank-torch-ppo-policy",
        hidden_dim=hidden,
        w1=model.fc1.weight.detach().cpu().reshape(-1).tolist(),
        b1=model.fc1.bias.detach().cpu().reshape(-1).tolist(),
        w2=model.fc2.weight.detach().cpu().reshape(-1).tolist(),
        b2=model.fc2.bias.detach().cpu().reshape(-1).tolist(),
        training_steps=total_env_steps,
        eval_win_rate=win_rate,
    )
    print(
        f"[pytorch PPO] done env_steps={total_env_steps} win_rate={win_rate * 100:.1f}% "
        f"saved={out_path}",
        flush=True,
    )


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Drive `tank_rl bridge` from Python (PyTorch PPO or zero-dep pure-Python ES)."
    )
    parser.add_argument(
        "--rl-bin",
        type=str,
        default=None,
        help="Path to tank_rl binary (auto-detected under target/debug or target/release if omitted).",
    )
    parser.add_argument("--steps", type=int, default=120, help="Total bridge step calls.")
    parser.add_argument("--envs", type=int, default=8, help="Parallel VecEnv count.")
    parser.add_argument("--threads", type=int, default=2, help="Rust worker thread count.")
    parser.add_argument("--hidden", type=int, default=32, help="MLP hidden layer width.")
    parser.add_argument(
        "--opponent",
        choices=("laika", "idle"),
        default="laika",
        help="VecEnv opponent mode.",
    )
    parser.add_argument(
        "--lr",
        type=float,
        default=None,
        help="Learning rate (defaults: 0.003 for PyTorch, 0.05 for pure-Python ES).",
    )
    parser.add_argument(
        "--sigma",
        type=float,
        default=0.08,
        help="Perturbation sigma for pure-Python ES fallback.",
    )
    parser.add_argument("--seed", type=int, default=2026, help="Random seed.")
    parser.add_argument(
        "--out",
        type=str,
        default="tools/sample_bots/trained_policy_weights.json",
        help="Output PolicyWeights JSON path.",
    )
    parser.add_argument(
        "--force-pure-python",
        action="store_true",
        help="Force zero-dependency pure-Python ES even if PyTorch is installed.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.steps <= 0 or args.envs <= 0 or args.hidden <= 0:
        print("error: --steps, --envs, and --hidden must be > 0", file=sys.stderr)
        return 2

    if args.rl_bin:
        rl_bin = Path(args.rl_bin)
    else:
        rl_bin = find_default_rl_bin()
        if rl_bin is None:
            print(
                "error: could not auto-locate tank_rl binary. Build it with `cargo build -p tank_rl` "
                "or pass --rl-bin <path>.",
                file=sys.stderr,
            )
            return 2

    if not rl_bin.is_file():
        print(f"error: tank_rl binary not found at '{rl_bin}'", file=sys.stderr)
        return 2

    torch_mod = None
    if not args.force_pure_python:
        try:
            import torch as _torch  # type: ignore

            torch_mod = _torch
        except ImportError:
            torch_mod = None

    bridge = TankRlBridge(
        rl_bin=rl_bin,
        envs=args.envs,
        threads=max(1, args.threads),
        opponent=args.opponent,
        seed=args.seed,
    )
    try:
        if torch_mod is not None:
            train_pytorch(args, bridge, torch_mod)
        else:
            train_pure_python(args, bridge)
    finally:
        bridge.close()

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
