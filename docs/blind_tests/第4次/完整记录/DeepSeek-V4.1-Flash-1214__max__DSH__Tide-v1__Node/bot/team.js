'use strict';
// 2v2 team coordination for the Tide bot (see research/notes/team.md).
//
// Hooks used by brain.js (every code path is gated on `me.team != null` + an active
// team context, so 1v1 play is byte-identical to v1):
//   plan(obs, info) -> ctx | null: called once per tick, before target selection.
//       ctx.targetId   focus enemy slot; brain navigates to / aims at / fires at it.
//       ctx.goalCell   optional navigation override (role experiments; null = default).
//       ctx.shot       filled by brain before firing: { id, eta, turn }.
//   say(obs, res) -> string | null: called from brain.finish; returns this tick's message.
//
// Team protocol (free text, <= 64 chars, engine delivers to the teammate next tick):
//   focus<id>      "my current focus target is enemy slot <id>"
//   kill<id>@<n>   "I just fired at enemy <id>; my bullet should hit in ~n ticks"
// The two copies are independent processes; messages can be dropped (5-tick per-slot
// cooldown, --no-team-chat) and are never required for correctness:
//   * Base target: each copy targets its nearest alive enemy (default strat=nearest, same
//     rule as the 1v1 move winner), so without chat both copies still fight independently.
//     The original prototype default `focus` (both copies focus the lowest alive enemy
//     slot) clustered both tanks on one Laika: on the 40-game teams set it scored 76:4
//     (38-2-0, loss at seed 13132004 side 1 in both chat modes), while `nearest` scored
//     80:0 (40-0-0); `split`/`split_near` also win that case.
//   * Pipelining (chat): when the teammate reports killX@n with n <= PIPE ticks to
//     impact, this copy stops aiming at X and pre-engages the other enemy, so the
//     second kill is already being set up when X dies. Pipelining is silent (the other
//     copy already starts on the other enemy as soon as X dies) and never interrupts
//     this copy's own shot that is already in flight.
//   * Join / focus (chat, "nearest" base): the lower-slot copy is the target leader;
//     its `focusX` pulls the follower onto its target when the two would otherwise
//     split. Under the default "focus" base both copies already agree, so a focus
//     announcement is mostly a confirmation / recovery after a missed pipeline.
//   * Every decision degrades gracefully: stale/missing/duplicate messages are ignored.
//
// Env knobs (experiments only; defaults are the shipped team policy):
//   TIDE_TEAM=0          disable all team logic (v1 behaviour inside team mode)
//   TIDE_TEAM_CHAT=0     do not emit say (same observable effect as --no-team-chat)
//   TIDE_TEAM_STRAT=focus|focus_team|nearest|split|split_near  base target rule (default nearest)
//   TIDE_TEAM_PIPE=10    ticks-to-impact threshold for pipelining (0 = never)
//   TIDE_TEAM_REFRESH=14 ticks between repeated focus announcements
//   TIDE_TEAM_JOIN=1     follow the leader's focus announcements (nearest base)
//   TIDE_TEAM_ROLE=0|1   1 = higher-slot copy takes a flank/support goal

const ENV = process.env;
function envNum(k, d) { const v = ENV[k]; if (v == null || v === '') return d; const n = Number(v); return Number.isFinite(n) ? n : d; }
function envStr(k, d) { const v = ENV[k]; return v == null || v === '' ? d : v; }

class Team {
  constructor(brain) {
    this.brain = brain;
    this.enabled = envNum('TIDE_TEAM', 1) !== 0;
    this.chat = envNum('TIDE_TEAM_CHAT', 1) !== 0;
    this.strat = envStr('TIDE_TEAM_STRAT', 'nearest');
    this.pipe = envNum('TIDE_TEAM_PIPE', 10);
    this.refresh = envNum('TIDE_TEAM_REFRESH', 14);
    this.join = envNum('TIDE_TEAM_JOIN', 1) !== 0;
    this.joinF = envNum('TIDE_TEAM_JOINF', 20);
    this.role = envNum('TIDE_TEAM_ROLE', 0);
    this.round = null;
    this.reset();
  }

  reset() {
    this.lastSayTick = -100;
    this.lastFocusId = null;
    this.lastFocusSay = -100;
    this.pendingKill = null; // { id, absTick, born } queued when a fire tick hits say cooldown
    this.selfShot = null;    // { id, absTick } my bullet already fired at target id
    this.selfAim = null;     // { id, until } turn-in-progress aim commitment at target id
    this.tmFocus = null;     // { id, tick } latest focus<id> from teammate
    this.tmKill = null;      // { id, eta, absTick, tick } latest kill<id>@<n> from teammate
    this.tmMsgCount = 0;
    if (this.brain) this.brain.teamCtx = null;
  }

  // ---- incoming team_msgs -------------------------------------------------
  parseMsgs(obs, myId) {
    const msgs = obs.team_msgs || [];
    if (!msgs.length) return;
    for (const m of msgs) {
      if (!m || m.from === myId) continue;
      const tick = Number.isFinite(m.tick) ? m.tick : obs.tick;
      const text = String(m.text || '');
      if (!text) continue;
      this.tmMsgCount++;
      for (const raw of text.split(/[^a-zA-Z0-9@]+/)) {
        if (!raw) continue;
        const tok = raw.toLowerCase();
        let mm = /^focus(\d+)$/.exec(tok);
        if (mm) {
          const id = Number(mm[1]);
          if (!this.tmFocus || tick >= this.tmFocus.tick) this.tmFocus = { id, tick };
          continue;
        }
        mm = /^kill(\d+)@(\d+)$/.exec(tok);
        if (mm) {
          const id = Number(mm[1]), eta = Number(mm[2]);
          const abs = tick + eta;
          if (!this.tmKill || abs >= this.tmKill.absTick || tick >= this.tmKill.tick) this.tmKill = { id, eta, absTick: abs, tick };
          continue;
        }
      }
    }
  }

  // ---- deterministic base target (both copies agree without chat) ---------
  baseTarget(obs, info, enemyIds, ourAlive, myIdx) {
    const { me, tanks, enemies } = info;
    let base = enemyIds[0];
    if (this.strat === 'focus_team') {
      // enemy nearest to our team centroid
      const ours = ourAlive.map(id => tanks.find(t => t.id === id)).filter(Boolean);
      const cx = ours.reduce((s, t) => s + t.x, 0) / Math.max(1, ours.length);
      const cy = ours.reduce((s, t) => s + t.y, 0) / Math.max(1, ours.length);
      let best = Infinity;
      for (const e of enemies) {
        const d = Math.hypot(e.x - cx, e.y - cy);
        if (d < best - 1e-9) { best = d; base = e.id; }
      }
    } else if (this.strat === 'nearest' || this.strat === 'split_near') {
      const nearestOf = (t) => {
        let b = enemyIds[0], bd = Infinity;
        for (const e of enemies) { const d = Math.hypot(e.x - t.x, e.y - t.y); if (d < bd) { bd = d; b = e.id; } }
        return b;
      };
      base = nearestOf(me);
      if (this.strat === 'split_near' && ourAlive.length > 1 && myIdx === 1) {
        const first = tanks.find(t => t.id === ourAlive[0]);
        if (first && nearestOf(first) === base && enemyIds.length > 1) base = enemyIds.find(id => id !== base);
      }
    } else if (this.strat === 'split') {
      base = enemyIds[Math.min(Math.max(myIdx, 0), enemyIds.length - 1)];
    }
    return base;
  }

  // ---- per-tick team plan --------------------------------------------------
  plan(obs, info) {
    if (!this.enabled) return null;
    if (this.round !== obs.round) { this.round = obs.round; this.reset(); }
    const { me, myId, tanks, enemies } = info;
    if (!enemies || enemies.length === 0) return null;
    this.parseMsgs(obs, myId);
    const now = obs.tick;
    const enemyIds = enemies.map(e => e.id).sort((a, b) => a - b);
    const aliveEnemy = (id) => enemyIds.indexOf(id) >= 0;
    const ourAlive = tanks.filter(t => t.alive && t.team === me.team).map(t => t.id).sort((a, b) => a - b);
    const myIdx = Math.max(0, ourAlive.indexOf(myId));
    const isLeader = myIdx === 0;
    const tmTank = tanks.find(t => t.id !== myId && t.team === me.team) || null;
    let target = this.baseTarget(obs, info, enemyIds, ourAlive, myIdx);

    // Own commitment: never abandon a bullet already fired / an aim turn in progress.
    const selfShotFresh = this.selfShot && aliveEnemy(this.selfShot.id) && this.selfShot.absTick >= now - 1;
    const selfAimFresh = !selfShotFresh && this.selfAim && aliveEnemy(this.selfAim.id) && now <= this.selfAim.until;
    let silent = false;
    let dbg = '';
    if (selfShotFresh) { target = this.selfShot.id; dbg = 'ownShot'; }
    else if (selfAimFresh) { target = this.selfAim.id; dbg = 'ownAim'; }
    else if (this.join && (this.strat === 'focus' || this.strat === 'focus_team' || this.strat === 'nearest')) {
      // chat-driven target adaptation relative to the base target
      const killFresh = this.tmKill && aliveEnemy(this.tmKill.id) && this.tmKill.absTick >= now - 1 && this.tmKill.tick >= now - 40;
      const killRem = killFresh ? this.tmKill.absTick - now : null;
      const focusFresh = this.tmFocus && aliveEnemy(this.tmFocus.id) && this.tmFocus.tick >= now - this.joinF;
      const otherOf = (id) => (enemyIds.length > 1 ? enemyIds.find(x => x !== id) : null);
      if (killFresh && killRem <= this.pipe && target === this.tmKill.id) {
        // teammate's bullet is about to land on our shared target: pre-engage the other enemy
        const other = otherOf(target);
        if (other != null) { target = other; silent = true; dbg = 'pipe'; }
      } else if (!isLeader) {
        // follower: join leader's target / kill when the two would otherwise split
        if (killFresh && killRem > this.pipe && target !== this.tmKill.id) { target = this.tmKill.id; dbg = 'joinK'; }
        else if (focusFresh && target !== this.tmFocus.id && !(killFresh && this.tmKill.id === this.tmFocus.id && killRem <= this.pipe)) { target = this.tmFocus.id; dbg = 'joinF'; }
      }
    }
    if (!aliveEnemy(target)) target = enemyIds[0];
    const ctx = {
      myId, targetId: target, goalCell: null, shot: null, silentTarget: silent,
      tmId: tmTank ? tmTank.id : null, tmAlive: !!(tmTank && tmTank.alive),
      aliveEnemies: enemyIds.length, isLeader, role: null,
      dbg: dbg + (this.tmFocus ? ' tmF=' + this.tmFocus.id : '') + (this.tmKill ? ' tmK@' + (this.tmKill.absTick - now) : ''),
    };
    // optional role split: higher-slot copy takes a flank cell next to the target
    if (this.role && !isLeader && enemyIds.length >= 1) {
      const tg = enemies.find(e => e.id === target);
      if (tg) {
        const { maze } = info;
        const tc = maze.cellOf(tg.x, tg.y);
        const nbs = maze.neighbors(tc[0], tc[1]);
        if (nbs.length >= 2) {
          const leaderTank = tanks.find(t => t.id === ourAlive[0]);
          let bestCell = null, bestD = -1;
          for (const [nc, nr] of nbs) {
            const c = maze.center(nc, nr);
            const d = leaderTank ? Math.hypot(c.x - leaderTank.x, c.y - leaderTank.y) : 0;
            if (d > bestD) { bestD = d; bestCell = [nc, nr]; }
          }
          if (bestCell) { ctx.goalCell = bestCell; ctx.role = 'support'; }
        }
      }
    }
    return ctx;
  }

  // ---- outgoing message ----------------------------------------------------
  say(obs, res) {
    if (!this.enabled || !this.chat) return null;
    const ctx = this.brain && this.brain.teamCtx;
    if (!ctx || ctx.aliveEnemies === 0) return null;
    const me = obs.me;
    if (!me || !me.alive || me.team == null) return null;
    if (obs.phase !== 'playing' && obs.phase !== 'aftermath') return null;
    const tanks = obs.tanks || [];
    const tmAlive = tanks.some(t => t.id !== obs.my_id && t.alive && t.team === me.team);
    if (!tmAlive) return null; // nobody to hear us
    const now = obs.tick;
    // Remember our own shot / aim commitment (independent of say cooldown).
    const shot = ctx.shot;
    if (shot && shot.id != null) {
      if (res && res.fire && shot.eta != null) {
        const abs = now + Math.max(1, Math.round(shot.eta));
        this.selfShot = { id: shot.id, absTick: abs };
        this.pendingKill = { id: shot.id, absTick: abs, born: now };
      } else if (shot.turn > 0 && shot.eta != null) {
        this.selfAim = { id: shot.id, until: now + shot.turn + 2 };
      }
    }
    if (now - this.lastSayTick < 5) return null; // engine: one accepted say per 5 ticks
    let msg = null;
    if (this.pendingKill) {
      const rem = this.pendingKill.absTick - now;
      if (rem >= 1 && now - this.pendingKill.born <= 8) {
        msg = 'kill' + this.pendingKill.id + '@' + Math.min(99, rem);
        this.lastFocusId = this.pendingKill.id;
        this.lastFocusSay = now;
      }
      this.pendingKill = null;
    }
    if (!msg && !ctx.silentTarget && ctx.targetId != null && (ctx.targetId !== this.lastFocusId || now - this.lastFocusSay >= this.refresh)) {
      msg = 'focus' + ctx.targetId;
      this.lastFocusId = ctx.targetId;
      this.lastFocusSay = now;
    }
    if (!msg) return null;
    this.lastSayTick = now;
    return msg.slice(0, 64);
  }
}

module.exports = { Team };
