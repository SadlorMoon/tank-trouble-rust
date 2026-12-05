// Pure 4399 v4.0 Visual Effects Engine (60/90/120Hz smooth particles & authentic 4399 shaders)
// Matches visual math from crates/tank_debug_app/src/render/vfx.rs.

import { getTeamColors, normalizeProjectileKey } from './sprites4399.js';

function pt(p) {
  if (!p) return null;
  if (Array.isArray(p)) return { x: Number(p[0]) || 0, y: Number(p[1]) || 0 };
  if (typeof p === 'object') return { x: Number(p.x) || 0, y: Number(p.y) || 0 };
  return null;
}

function hexToRgba(hex, alpha01) {
  const a = Math.max(0, Math.min(1, alpha01));
  const clean = String(hex || '#FFFFFF').replace('#', '');
  const n = parseInt(clean.length === 3 ? clean.split('').map((c) => c + c).join('') : clean, 16) || 0;
  const r = (n >> 16) & 255;
  const g = (n >> 8) & 255;
  const b = n & 255;
  return `rgba(${r},${g},${b},${a.toFixed(3)})`;
}

function localPt(cx, cy, angleDeg, scale, lx, ly) {
  const rad = (angleDeg * Math.PI) / 180;
  const s = Math.sin(rad);
  const c = Math.cos(rad);
  return {
    x: cx + scale * (c * lx - s * ly),
    y: cy + scale * (s * lx + c * ly),
  };
}

// Deterministic fast PRNG for per-tick laser aimer flicker & death-ray lightning
function hashRng(seed) {
  let s = (seed >>> 0) || 0x43991337;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function segmentIntersect(a1, a2, b1, b2) {
  const rx = a2.x - a1.x;
  const ry = a2.y - a1.y;
  const sx = b2.x - b1.x;
  const sy = b2.y - b1.y;
  const denom = rx * sy - ry * sx;
  if (Math.abs(denom) <= 1e-7) return null;
  const qpx = b1.x - a1.x;
  const qpy = b1.y - a1.y;
  const t = (qpx * sy - qpy * sx) / denom;
  const u = (qpx * ry - qpy * rx) / denom;
  if (t >= 0 && t <= 1 && u >= 0 && u <= 1) {
    return { x: a1.x + rx * t, y: a1.y + ry * t };
  }
  return null;
}

const MAX_CLOUDS = 240;
const MAX_DEBRIS = 96;
const MAX_SPARKS = 180;

export class Vfx4399 {
  constructor() {
    this.clouds = [];
    this.debris = [];
    this.flashes = [];
    this.sparks = [];
    this.shake = 0;
    this.shakeOffset = { x: 0, y: 0 };
    this.lastEventSeq = -1;
    this.lastTick = -1;
    this.lastRound = -1;
    this.prevAlive = new Map();
    this.timeSec = 0;
  }

  reset() {
    this.clouds.length = 0;
    this.debris.length = 0;
    this.flashes.length = 0;
    this.sparks.length = 0;
    this.shake = 0;
    this.shakeOffset = { x: 0, y: 0 };
    this.lastEventSeq = -1;
    this.lastTick = -1;
    this.lastRound = -1;
    this.prevAlive.clear();
  }

  update(dtSec, snap) {
    const dt = Math.min(0.08, Math.max(0, dtSec));
    this.timeSec += dt;
    const dtTicks = dt * 25.0; // Normalized to 25Hz 4399 simulation units

    if (snap && snap.valid) {
      const round = Number(snap.round) || 0;
      const tick = Number(snap.tick) || 0;
      if (this.lastRound !== -1 && (round !== this.lastRound || tick < this.lastTick - 2)) {
        this.reset();
      }
      this.lastRound = round;

      const unit = (Number(snap.scale) || 50) / 50.0;
      const aiMask = Number(snap.ai_mask) || 0;
      const isTeam2v2 = Boolean(snap.team_2v2);

      // Consume discrete explosion events once per event_seq
      const seq = snap.event_seq;
      const isNewSeq = seq === undefined || seq === null ? tick !== this.lastTick : seq !== this.lastEventSeq;
      if (isNewSeq) {
        if (seq !== undefined && seq !== null) this.lastEventSeq = seq;
        if (Array.isArray(snap.explosions)) {
          for (const ex of snap.explosions) {
            this._spawnExplosion(ex, unit, aiMask, isTeam2v2);
          }
        }
      }

      // Also emit subtle continuous exhaust & tank-death fallback if a tick advanced
      if (tick !== this.lastTick) {
        this.lastTick = tick;
        this._emitTickTrails(snap, unit, aiMask, isTeam2v2);
      }
    }

    // Advance particles continuously at render refresh rate (60/90/120Hz smooth!)
    const damp93 = Math.pow(0.93, dtTicks);
    const damp97 = Math.pow(0.97, dtTicks);
    const damp89 = Math.pow(0.89, dtTicks);

    for (let i = this.clouds.length - 1; i >= 0; i--) {
      const c = this.clouds[i];
      const damp = c.damping === 0.93 ? damp93 : Math.pow(c.damping, dtTicks);
      c.radius += c.growth * dtTicks;
      c.alpha -= c.fade * dtTicks;
      c.x += c.vx * dtTicks;
      c.y += c.vy * dtTicks;
      c.vx *= damp;
      c.vy *= damp;
      if (c.alpha <= 0) {
        this.clouds.splice(i, 1);
      }
    }

    for (let i = this.debris.length - 1; i >= 0; i--) {
      const d = this.debris[i];
      d.age += dtTicks;
      d.x += d.vx * dtTicks;
      d.y += d.vy * dtTicks;
      d.angle += d.spin * dtTicks;
      d.vx *= damp97;
      d.vy *= damp97;
      d.spin *= damp97;
      if (d.age > 35 || Math.hypot(d.vx, d.vy) < 0.45 * d.unit) {
        d.alpha -= 4.5 * dtTicks;
      }
      if (d.alpha <= 0) {
        this.debris.splice(i, 1);
      }
    }

    for (let i = this.sparks.length - 1; i >= 0; i--) {
      const sp = this.sparks[i];
      sp.age += dtTicks;
      sp.x += sp.vx * dtTicks;
      sp.y += sp.vy * dtTicks;
      sp.vx *= damp89;
      sp.vy *= damp89;
      if (sp.age >= sp.lifetime) {
        this.sparks.splice(i, 1);
      }
    }

    for (let i = this.flashes.length - 1; i >= 0; i--) {
      const fl = this.flashes[i];
      fl.age += dtTicks;
      if (fl.age >= fl.lifetime) {
        this.flashes.splice(i, 1);
      }
    }

    if (this.shake > 0) {
      this.shake = Math.max(0, this.shake - 0.55 * dtTicks);
      const amp = this.shake * 0.5;
      this.shakeOffset.x = (Math.random() * 2 - 1) * amp;
      this.shakeOffset.y = (Math.random() * 2 - 1) * amp;
    } else {
      this.shakeOffset.x = 0;
      this.shakeOffset.y = 0;
    }
  }

  _emitTickTrails(snap, unit, aiMask, isTeam2v2 = false) {
    // Emit rocket exhaust smoke for Homing & RC Missiles
    if (Array.isArray(snap.projectiles)) {
      for (const proj of snap.projectiles) {
        const kind = normalizeProjectileKey(proj.kind);
        if (kind !== 'homing' && kind !== 'remote') continue;
        if (this.clouds.length >= MAX_CLOUDS) break;
        const rad = ((Number(proj.angle) || 0) * Math.PI) / 180;
        const bx = Number(proj.x) - Math.sin(rad) * 4.5 * unit;
        const by = Number(proj.y) + Math.cos(rad) * 4.5 * unit;
        let color = '#8C8C8C';
        if (kind === 'homing' && proj.locked && proj.target !== null && proj.target !== undefined) {
          color = getTeamColors(proj.target, aiMask, isTeam2v2).vecTurret;
        }
        this.clouds.push({
          x: bx + (Math.random() - 0.5) * 1.5 * unit,
          y: by + (Math.random() - 0.5) * 1.5 * unit,
          vx: (Math.random() - 0.5) * 0.5 * unit,
          vy: (Math.random() - 0.5) * 0.5 * unit,
          radius: 2.6 * unit,
          growth: 0.1 * unit,
          damping: 0.94,
          alpha: 68,
          fade: 4.5 + Math.random() * 2.5,
          color,
          ground: false,
          soft: kind === 'remote',
        });
      }
    }

    // Track tank alive state as a safety net so deaths always trigger smoke/debris even if explosion list was omitted
    if (Array.isArray(snap.tanks)) {
      for (const t of snap.tanks) {
        const wasAlive = this.prevAlive.get(t.id);
        this.prevAlive.set(t.id, Boolean(t.alive));
        if (wasAlive === true && !t.alive) {
          const hasExplicit = Array.isArray(snap.explosions) && snap.explosions.some((e) => e.owner === t.id && String(e.kind).toLowerCase().includes('tank'));
          if (!hasExplicit) {
            this._spawnExplosion({ x: t.x, y: t.y, owner: t.id, kind: 'tank' }, unit, aiMask, isTeam2v2);
          }
        }
      }
    }
  }

  _spawnExplosion(ex, unit, aiMask, isTeam2v2 = false) {
    const x = Number(ex.x) || 0;
    const y = Number(ex.y) || 0;
    const owner = Number(ex.owner) || 0;
    const kind = String(ex.kind || 'tank').toLowerCase();

    if (kind.includes('poof') || kind.includes('bullet')) {
      for (let i = 0; i < 8; i++) {
        if (this.clouds.length >= MAX_CLOUDS) break;
        const a = Math.random() * Math.PI * 2;
        const spd = (0.4 + Math.random() * 1.4) * unit;
        const shade = 0x55 + Math.floor(Math.random() * 0x55);
        this.clouds.push({
          x,
          y,
          vx: Math.cos(a) * spd,
          vy: Math.sin(a) * spd,
          radius: 2.3 * unit,
          growth: 0.06 * unit,
          damping: 0.91,
          alpha: 75,
          fade: 11 + Math.random() * 3,
          color: `rgb(${shade},${shade},${shade})`,
          ground: false,
          soft: false,
        });
      }
      return;
    }

    if (kind.includes('crate')) {
      for (let i = 0; i < 10; i++) {
        if (this.clouds.length >= MAX_CLOUDS) break;
        const a = Math.random() * Math.PI * 2;
        const spd = (0.6 + Math.random() * 1.8) * unit;
        this.clouds.push({
          x,
          y,
          vx: Math.cos(a) * spd,
          vy: Math.sin(a) * spd,
          radius: 4.5 * unit,
          growth: 0.1 * unit,
          damping: 0.85,
          alpha: 65,
          fade: 4.5 + Math.random() * 2,
          color: '#AAAAAA',
          ground: true,
          soft: false,
        });
      }
      return;
    }

    const isTank = kind.includes('tank');
    const isFragOrMine = kind.includes('frag') || kind.includes('mine');
    const cloudCount = isTank ? 12 : isFragOrMine ? 10 : 8;
    const baseDiameter = isTank ? 16 : isFragOrMine ? 14.5 : 10;

    // 4399 dark charcoal / grey expanding smoke clouds
    for (let i = 0; i < cloudCount; i++) {
      if (this.clouds.length >= MAX_CLOUDS) break;
      const a = Math.random() * Math.PI * 2;
      const spd = (0.6 + Math.random() * (isTank ? 2.8 : 2.2)) * unit;
      const g = 0x16 + Math.floor(Math.random() * 0x3b);
      this.clouds.push({
        x: x + Math.cos(a) * 2.5 * unit,
        y: y + Math.sin(a) * 2.5 * unit,
        vx: Math.cos(a) * spd,
        vy: Math.sin(a) * spd,
        radius: (baseDiameter * 0.5) * (0.75 + Math.random() * 0.45) * unit,
        growth: 0.24 * unit,
        damping: 0.93,
        alpha: 92 + Math.random() * 8,
        fade: 2.4 + Math.random() * 1.4,
        color: `rgb(${g},${g},${g})`,
        ground: false,
        soft: false,
      });
    }

    // Blast flash
    this.flashes.push({
      x,
      y,
      radius: (isTank ? 13 : isFragOrMine ? 11 : 8) * unit,
      age: 0,
      lifetime: isTank ? 6.5 : 5.0,
    });

    // Sparks
    const sparkCount = isTank ? 16 : 10;
    const teamColor = getTeamColors(owner, aiMask, isTeam2v2).vecTurret;
    for (let i = 0; i < sparkCount; i++) {
      if (this.sparks.length >= MAX_SPARKS) break;
      const a = Math.random() * Math.PI * 2;
      const spd = (1.6 + Math.random() * 4.5) * unit;
      this.sparks.push({
        x,
        y,
        vx: Math.cos(a) * spd,
        vy: Math.sin(a) * spd,
        radius: (1.2 + Math.random() * 1.1) * unit,
        color: i % 3 === 0 ? '#E7953A' : i % 3 === 1 ? teamColor : '#222222',
        age: 0,
        lifetime: 8 + Math.random() * 8,
      });
    }

    // Spinning tank hull debris chunks (exact 4399 8-piece shatter)
    if (isTank) {
      const colors = getTeamColors(owner, aiMask, isTeam2v2);
      for (let i = 0; i < 8; i++) {
        if (this.debris.length >= MAX_DEBRIS) break;
        const a = Math.random() * Math.PI * 2;
        const spd = (1.0 + Math.random() * 3.0) * (unit / 1.45);
        const raw = [];
        let cx = 0;
        let cy = 0;
        for (let k = 0; k < 4; k++) {
          const px = Math.floor(Math.random() * 10) - 5;
          const py = Math.floor(Math.random() * 10) - 5;
          raw.push({ x: px, y: py });
          cx += px;
          cy += py;
        }
        cx /= 4;
        cy /= 4;
        const corners = raw.map((p) => ({ x: p.x - cx, y: p.y - cy }));
        this.debris.push({
          x: x + Math.cos(a) * spd * (2 + Math.random() * 4),
          y: y + Math.sin(a) * spd * (2 + Math.random() * 4),
          vx: Math.cos(a) * spd,
          vy: Math.sin(a) * spd,
          angle: Math.random() * 360,
          spin: (Math.random() * 2 - 1) * 45,
          corners,
          color: Math.random() > 0.4 ? colors.body : colors.vecTurret,
          alpha: 100,
          age: 0,
          unit,
        });
      }
      this.shake = Math.max(this.shake, 7.0);
    } else if (isFragOrMine) {
      this.shake = Math.max(this.shake, 4.5);
    } else {
      this.shake = Math.max(this.shake, 2.5);
    }
  }

  getShakePixels(viewScale) {
    return {
      x: Math.round(this.shakeOffset.x * viewScale),
      y: Math.round(this.shakeOffset.y * viewScale),
    };
  }

  drawGroundClouds(ctx, ox, oy, viewScale) {
    this._drawClouds(ctx, ox, oy, viewScale, true);
  }

  drawAirParticles(ctx, ox, oy, viewScale) {
    this._drawClouds(ctx, ox, oy, viewScale, false);

    // Sparks
    for (const sp of this.sparks) {
      const life = Math.max(0, 1 - sp.age / sp.lifetime);
      const r = sp.radius * (0.45 + life * 0.55) * viewScale;
      const sx = ox + sp.x * viewScale;
      const sy = oy + sp.y * viewScale;
      ctx.save();
      ctx.globalAlpha = life * 0.85;
      ctx.fillStyle = sp.color;
      ctx.beginPath();
      ctx.arc(sx, sy, Math.max(1, r), 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }

    // Tank debris polygons
    for (const d of this.debris) {
      const alpha = Math.max(0, Math.min(1, d.alpha / 100));
      if (alpha <= 0.01) continue;
      const sx = ox + d.x * viewScale;
      const sy = oy + d.y * viewScale;
      ctx.save();
      ctx.globalAlpha = alpha;
      ctx.translate(sx, sy);
      ctx.rotate((d.angle * Math.PI) / 180);
      const s = d.unit * viewScale;
      ctx.beginPath();
      for (let i = 0; i < d.corners.length; i++) {
        const c = d.corners[i];
        if (i === 0) ctx.moveTo(c.x * s, c.y * s);
        else ctx.lineTo(c.x * s, c.y * s);
      }
      ctx.closePath();
      ctx.fillStyle = d.color;
      ctx.fill();
      ctx.strokeStyle = '#111111';
      ctx.lineWidth = Math.max(0.8, 0.9 * s);
      ctx.stroke();
      ctx.restore();
    }
  }

  _drawClouds(ctx, ox, oy, viewScale, groundOnly) {
    for (const c of this.clouds) {
      if (c.ground !== groundOnly) continue;
      const alpha = Math.max(0, Math.min(1, c.alpha / 100));
      if (alpha <= 0.01 || c.radius <= 0) continue;
      const sx = ox + c.x * viewScale;
      const sy = oy + c.y * viewScale;
      const sr = c.radius * viewScale;
      if (sr < 0.8) continue;

      ctx.save();
      ctx.globalAlpha = alpha;
      const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
      if (c.soft) {
        grad.addColorStop(0, c.color);
        grad.addColorStop(0.5, c.color);
        grad.addColorStop(1, 'rgba(0,0,0,0)');
      } else {
        grad.addColorStop(0, c.color);
        grad.addColorStop(0.74, c.color);
        grad.addColorStop(1, 'rgba(0,0,0,0)');
      }
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(sx, sy, sr, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }
  }

  drawBlastFlashes(ctx, ox, oy, viewScale) {
    for (const fl of this.flashes) {
      const progress = Math.min(1, fl.age / fl.lifetime);
      const alpha = 1 - progress;
      if (alpha <= 0.01) continue;
      const sx = ox + fl.x * viewScale;
      const sy = oy + fl.y * viewScale;
      const sr = fl.radius * (1 + progress) * viewScale;
      ctx.save();
      const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
      grad.addColorStop(0, `rgba(255,255,255,${alpha.toFixed(3)})`);
      grad.addColorStop(0.24, `rgba(255,237,204,${alpha.toFixed(3)})`);
      grad.addColorStop(0.48, `rgba(255,189,121,${(alpha * 0.55).toFixed(3)})`);
      grad.addColorStop(0.75, `rgba(238,101,64,${(alpha * 0.22).toFixed(3)})`);
      grad.addColorStop(1, 'rgba(238,101,64,0)');
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(sx, sy, sr, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }
  }

  /**
   * Dotted laser aimer flicker matching desktop render/vfx.rs aimers().
   */
  drawAimers(ctx, snap, ox, oy, viewScale) {
    if (!Array.isArray(snap.aimers) || snap.aimers.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const tick = Number(snap.tick) || 0;

    for (const aim of snap.aimers) {
      const pts = Array.isArray(aim.points) ? aim.points.map(pt).filter(Boolean) : [];
      if (pts.length < 2) continue;
      const owner = Number(aim.owner) || 0;
      const color = getTeamColors(owner, aiMask, isTeam2v2).vecTurret;
      const rand = hashRng((tick * 2654435761) ^ (owner * 1013904223));

      const stride = 2.0 * unit;
      let remaining = 0;
      let lit = false;
      let run = 0;
      let segments = 0;

      ctx.save();
      ctx.lineCap = 'butt';
      ctx.lineJoin = 'round';
      ctx.beginPath();

      for (let i = 0; i < pts.length - 1; i++) {
        const p0 = pts[i];
        const p1 = pts[i + 1];
        const len = Math.hypot(p1.x - p0.x, p1.y - p0.y);
        if (len <= 1e-6) continue;
        let covered = 0;
        while (covered + 1e-6 < len) {
          if (remaining <= 1e-6) {
            if (segments >= 100) break;
            segments++;
            remaining = stride;
            lit = rand() > 0.69 && run < 2;
            run = lit ? run + 1 : 0;
            if (lit) {
              const f = covered / len;
              ctx.moveTo(
                ox + (p0.x + (p1.x - p0.x) * f) * viewScale,
                oy + (p0.y + (p1.y - p0.y) * f) * viewScale
              );
            }
          }
          const step = Math.min(remaining, len - covered);
          covered += step;
          remaining -= step;
          const visible = Math.max(0, Math.min(step, remaining + step - 0.48 * unit));
          if (lit && visible > 1e-6) {
            const f = (covered - step + visible) / len;
            ctx.lineTo(
              ox + (p0.x + (p1.x - p0.x) * f) * viewScale,
              oy + (p0.y + (p1.y - p0.y) * f) * viewScale
            );
          }
        }
        if (segments >= 100) break;
      }

      ctx.strokeStyle = 'rgba(0,0,0,0.36)';
      ctx.lineWidth = Math.max(2.0, 2.7 * unit * viewScale);
      ctx.stroke();

      ctx.strokeStyle = color;
      ctx.lineWidth = Math.max(1.3, 1.75 * unit * viewScale);
      ctx.stroke();
      ctx.restore();
    }
  }

  /**
   * Fired laser beam with shadow & smooth decay.
   */
  drawLasers(ctx, snap, ox, oy, viewScale) {
    if (!Array.isArray(snap.lasers) || snap.lasers.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);

    for (const beam of snap.lasers) {
      const pts = Array.isArray(beam.points) ? beam.points.map(pt).filter(Boolean) : [];
      if (pts.length < 2) continue;
      const owner = Number(beam.owner) || 0;
      const age = Number(beam.age) || 0;
      const fade = Math.max(0.25, 1 - age * 0.06);
      const color = getTeamColors(owner, aiMask, isTeam2v2).vecTurret;

      ctx.save();
      ctx.globalAlpha = fade;
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.beginPath();
      for (let i = 0; i < pts.length; i++) {
        const sx = ox + pts[i].x * viewScale;
        const sy = oy + pts[i].y * viewScale;
        if (i === 0) ctx.moveTo(sx, sy);
        else ctx.lineTo(sx, sy);
      }

      ctx.strokeStyle = 'rgba(0,0,0,0.32)';
      ctx.lineWidth = Math.max(2.6, 3.3 * unit * viewScale);
      ctx.stroke();

      ctx.strokeStyle = color;
      ctx.lineWidth = Math.max(1.8, 2.2 * unit * viewScale);
      ctx.stroke();

      ctx.strokeStyle = 'rgba(255,255,255,0.45)';
      ctx.lineWidth = Math.max(0.8, 0.85 * unit * viewScale);
      ctx.stroke();
      ctx.restore();
    }
  }

  /**
   * Death Ray charging energy orb + dual-scroll wall-piercing blazing beam + wall lightning arcs.
   */
  drawDeathRays(ctx, snap, ox, oy, viewScale) {
    if (!Array.isArray(snap.death_rays) || snap.death_rays.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);
    const tick = Number(snap.tick) || 0;
    const walls = Array.isArray(snap.walls) ? snap.walls : [];

    for (const ray of snap.death_rays) {
      const owner = Number(ray.owner) || 0;
      const c = getTeamColors(owner, aiMask, isTeam2v2);
      const rgb = c.energy;
      const originPt = pt(ray.origin) || (Array.isArray(ray.points) && pt(ray.points[0]));
      if (!originPt) continue;
      const sx0 = ox + originPt.x * viewScale;
      const sy0 = oy + originPt.y * viewScale;

      const phaseStr = String(ray.phase || '').toLowerCase();
      const rayTick = Number(ray.tick ?? ray.warmup_left ?? 0);
      const isCharging = phaseStr.includes('charg') || phaseStr.includes('warm') || Number(ray.warmup_left) > 0;
      const isActive = phaseStr.includes('activ') || phaseStr.includes('fire') || Number(ray.thickness) > 0 || (Array.isArray(ray.points) && ray.points.length >= 2 && !isCharging);

      // Charge orb at muzzle
      if (isCharging || Number(ray.charge_radius) > 0) {
        const pulse = 0.5 + 0.5 * Math.sin(this.timeSec * 36);
        const baseR = (Number(ray.charge_radius) || (4.5 * unit)) * viewScale;
        const outer = baseR * (1.45 + 0.45 * pulse);

        ctx.save();
        const grad = ctx.createRadialGradient(sx0, sy0, 0, sx0, sy0, outer);
        grad.addColorStop(0, 'rgba(255,255,255,1)');
        grad.addColorStop(0.38, 'rgba(255,255,255,0.95)');
        grad.addColorStop(0.62, hexToRgba(rgb, 0.9));
        grad.addColorStop(0.84, hexToRgba(rgb, 0.45));
        grad.addColorStop(1, hexToRgba(rgb, 0));
        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.arc(sx0, sy0, outer, 0, Math.PI * 2);
        ctx.fill();

        // Crackling inward charge arcs
        const rand = hashRng((tick * 977) ^ (owner * 31337) ^ 0xc4a8);
        const spokes = 5;
        ctx.lineCap = 'round';
        ctx.lineJoin = 'round';
        for (let k = 0; k < spokes; k++) {
          const a = rand() * Math.PI * 2;
          const reach = outer * (1.2 + 0.75 * rand());
          const midA = a + (rand() - 0.5) * 0.55;
          const midR = reach * 0.55;
          ctx.beginPath();
          ctx.moveTo(sx0 + Math.cos(a) * reach, sy0 + Math.sin(a) * reach);
          ctx.lineTo(sx0 + Math.cos(midA) * midR, sy0 + Math.sin(midA) * midR);
          ctx.lineTo(sx0, sy0);
          ctx.strokeStyle = hexToRgba(rgb, 0.72);
          ctx.lineWidth = Math.max(1.2, 1.35 * unit * viewScale);
          ctx.stroke();
          ctx.strokeStyle = 'rgba(255,255,255,0.9)';
          ctx.lineWidth = Math.max(0.6, 0.65 * unit * viewScale);
          ctx.stroke();
        }
        ctx.restore();
      }

      if (!isActive) continue;

      let pts = Array.isArray(ray.points) ? ray.points.map(pt).filter(Boolean) : [];
      if (pts.length < 2 && ray.end) {
        const ep = pt(ray.end);
        if (ep) pts = [originPt, ep];
      }
      if (pts.length < 2) continue;

      const baseThick = Number(ray.thickness) || (5.2 * unit);
      const width = baseThick * (1 + 0.14 * Math.sin(this.timeSec * 42 + rayTick)) * viewScale;

      ctx.save();
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.beginPath();
      for (let i = 0; i < pts.length; i++) {
        const px = ox + pts[i].x * viewScale;
        const py = oy + pts[i].y * viewScale;
        if (i === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }

      // Outer team halo, dark core edge, team body, blazing white-blue inner core
      ctx.strokeStyle = hexToRgba(rgb, 0.28);
      ctx.lineWidth = width + 3.0 * unit * viewScale;
      ctx.stroke();

      ctx.strokeStyle = 'rgba(37,35,51,0.85)';
      ctx.lineWidth = width + 0.8 * unit * viewScale;
      ctx.stroke();

      ctx.strokeStyle = hexToRgba(rgb, 0.94);
      ctx.lineWidth = width;
      ctx.stroke();

      ctx.strokeStyle = 'rgba(225,244,255,0.95)';
      ctx.lineWidth = width * 0.56;
      ctx.stroke();

      ctx.strokeStyle = '#FFFFFF';
      ctx.lineWidth = width * 0.28;
      ctx.stroke();

      // Jagged lightning arcs where beam pierces maze walls
      if (walls.length > 0) {
        const arcRand = hashRng((tick * 1337) ^ (owner * 7919) ^ 0xd3a7);
        for (let i = 0; i < pts.length - 1; i++) {
          const pA = pts[i];
          const pB = pts[i + 1];
          for (let wIdx = 0; wIdx < walls.length; wIdx++) {
            const w = walls[wIdx];
            const hit = segmentIntersect(pA, pB, { x: w[0], y: w[1] }, { x: w[2], y: w[3] });
            if (hit && arcRand() <= 0.55) {
              let cx = ox + hit.x * viewScale;
              let cy = oy + hit.y * viewScale;
              ctx.beginPath();
              ctx.moveTo(cx, cy);
              for (let s = 0; s < 6; s++) {
                cx += (arcRand() * 10 - 5) * unit * viewScale;
                cy += (arcRand() * 10 - 5) * unit * viewScale;
                ctx.lineTo(cx, cy);
              }
              ctx.strokeStyle = hexToRgba(rgb, 0.72);
              ctx.lineWidth = Math.max(1.2, 1.45 * unit * viewScale);
              ctx.stroke();
              ctx.strokeStyle = 'rgba(255,255,255,0.88)';
              ctx.lineWidth = Math.max(0.65, 0.7 * unit * viewScale);
              ctx.stroke();
            }
          }
        }
      }
      ctx.restore();
    }
  }

  /**
   * Shield energy field with pulse wave, hex ripple grid, and directional impact shockwaves.
   */
  drawShields(ctx, snap, ox, oy, viewScale, tankPoses) {
    if (!Array.isArray(snap.equipment) || snap.equipment.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);

    for (const eq of snap.equipment) {
      const kind = String(eq.kind || eq.type || '').toLowerCase();
      if (kind !== 'shield') continue;
      const radius = Number(eq.radius) || 0;
      if (radius <= 0.5) continue;
      const owner = Number(eq.owner) || 0;
      const pose = tankPoses.get(owner);
      const cx = pose ? pose.x : Number(eq.x ?? eq.center?.[0] ?? 0);
      const cy = pose ? pose.y : Number(eq.y ?? eq.center?.[1] ?? 0);
      const sx = ox + cx * viewScale;
      const sy = oy + cy * viewScale;
      const sr = radius * viewScale;

      const colors = getTeamColors(owner, aiMask, isTeam2v2);
      const tint = colors.vecTurret;
      const impactsLeft = eq.impacts_left !== undefined ? Number(eq.impacts_left) : 2;
      const isDoubleLayer = impactsLeft >= 2;
      const isSingleLayer = impactsLeft === 1;
      const pulse = 0.5 + 0.5 * Math.sin(this.timeSec * (isSingleLayer ? 12.5 : 5.5) + owner * 1.3);
      const strength = impactsLeft === 0 ? 0.56 : isSingleLayer ? 0.78 + 0.14 * pulse : 1.0;
      const wavePhase = ((Number(eq.wave_phase ?? eq.age) || 0) % 30) / 30;
      const rawImpacts = Array.isArray(eq.impacts) ? eq.impacts.filter(Boolean) : [];
      const rawCx = Number(eq.x ?? eq.center?.[0] ?? cx);
      const rawCy = Number(eq.y ?? eq.center?.[1] ?? cy);
      const impacts = rawImpacts.map((imp) => {
        if (Array.isArray(imp)) {
          return {
            dx: Number(imp[0]) - rawCx,
            dy: Number(imp[1]) - rawCy,
            age: Number(imp[2]) || 0,
          };
        }
        return {
          dx: Number(imp.dx ?? imp.offset?.[0] ?? imp.x ?? 1),
          dy: Number(imp.dy ?? imp.offset?.[1] ?? imp.y ?? 0),
          age: Number(imp.age) || 0,
        };
      });

      ctx.save();
      // 1. Hexagonal ripple grid when recently hit
      const activeImpacts = impacts.filter((imp) => (Number(imp.age) || 0) < 12);
      if (activeImpacts.length > 0) {
        this._drawShieldHexGrid(ctx, sx, sy, sr, unit * viewScale, tint, strength, activeImpacts, viewScale);
      }

      // 2. Translucent team-colored shield disc (matches eq_shield.as 51% alpha disc)
      const discGrad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
      discGrad.addColorStop(0, hexToRgba(tint, 0.36 * strength));
      discGrad.addColorStop(0.76, hexToRgba(tint, 0.44 * strength));
      discGrad.addColorStop(0.95, hexToRgba(tint, 0.52 * strength));
      discGrad.addColorStop(1, hexToRgba(tint, 0));
      ctx.fillStyle = discGrad;
      ctx.beginPath();
      ctx.arc(sx, sy, sr, 0, Math.PI * 2);
      ctx.fill();

      // 3. Expanding white internal energy wave ring
      const peak = 0.08 + 0.34 * wavePhase;
      const inner = Math.max(0, peak - 0.14);
      const outer = Math.min(0.85, peak + 0.18);
      const waveGrad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
      waveGrad.addColorStop(0, `rgba(255,255,255,${(0.07 * strength).toFixed(3)})`);
      waveGrad.addColorStop(inner, `rgba(255,255,255,${(0.09 * strength).toFixed(3)})`);
      waveGrad.addColorStop(peak, `rgba(255,255,255,${(0.58 * strength).toFixed(3)})`);
      waveGrad.addColorStop(outer, 'rgba(255,255,255,0)');
      waveGrad.addColorStop(1, 'rgba(255,255,255,0)');
      ctx.fillStyle = waveGrad;
      ctx.beginPath();
      ctx.arc(sx, sy, sr * 0.72, 0, Math.PI * 2);
      ctx.fill();

      // 3.5. Brawl Shield Charge Clarity Ring (guard radii >= 0.5 so expanding/shrinking shields never pass negative radius to ctx.arc)
      if (isDoubleLayer && sr >= 3.0) {
        const outerR = Math.max(0.5, sr * 0.985);
        ctx.beginPath();
        ctx.arc(sx, sy, outerR, 0, Math.PI * 2);
        ctx.strokeStyle = hexToRgba(tint, 0.72);
        ctx.lineWidth = Math.max(1.4, 1.8 * unit * viewScale);
        ctx.stroke();

        const innerR = outerR - Math.max(1.2, 1.35 * unit * viewScale);
        if (innerR > 0.5) {
          ctx.beginPath();
          ctx.arc(sx, sy, innerR, 0, Math.PI * 2);
          ctx.strokeStyle = `rgba(255,255,255,${(0.45 + 0.18 * pulse).toFixed(3)})`;
          ctx.lineWidth = Math.max(0.9, 1.0 * unit * viewScale);
          ctx.stroke();
        }

        // Subtle rotating 6-facet hexagonal outer shimmer
        const rot = this.timeSec * 0.55 + owner * 0.7;
        ctx.beginPath();
        for (let k = 0; k < 6; k++) {
          const a = rot + (k / 6) * Math.PI * 2;
          const hx = sx + Math.cos(a) * (sr * 0.94);
          const hy = sy + Math.sin(a) * (sr * 0.94);
          if (k === 0) ctx.moveTo(hx, hy);
          else ctx.lineTo(hx, hy);
        }
        ctx.closePath();
        ctx.strokeStyle = `rgba(255,255,255,${(0.22 + 0.1 * pulse).toFixed(3)})`;
        ctx.lineWidth = Math.max(0.8, 0.9 * unit * viewScale);
        ctx.stroke();
      } else if (isSingleLayer && sr >= 2.0) {
        const warnR = Math.max(0.5, sr * (0.91 + 0.03 * pulse));
        ctx.save();
        ctx.setLineDash([Math.max(4, sr * 0.24), Math.max(3, sr * 0.14)]);
        ctx.lineDashOffset = -this.timeSec * 22;
        ctx.beginPath();
        ctx.arc(sx, sy, warnR, 0, Math.PI * 2);
        ctx.strokeStyle = `rgba(255,255,255,${(0.55 + 0.35 * pulse).toFixed(3)})`;
        ctx.lineWidth = Math.max(1.3, 1.65 * unit * viewScale);
        ctx.stroke();
        ctx.restore();
      }

      // 4. Directional impact shockwave arcs
      ctx.lineCap = 'round';
      for (const imp of activeImpacts) {
        const age = Number(imp.age) || 0;
        const t = age / 12.0;
        const dx = Number(imp.dx ?? imp.offset?.[0] ?? imp.x ?? 1);
        const dy = Number(imp.dy ?? imp.offset?.[1] ?? imp.y ?? 0);
        const ang = Math.atan2(dy, dx);
        const wr = Math.max(0.5, sr * (0.84 - 0.28 * t));
        const sweep = 0.42 + 0.9 * t;
        const light = Math.pow(1 - t, 1.8) * 0.92;

        ctx.beginPath();
        ctx.arc(sx, sy, wr, ang - sweep, ang + sweep);
        ctx.strokeStyle = `rgba(255,241,222,${(light * 0.34).toFixed(3)})`;
        ctx.lineWidth = sr * 0.13;
        ctx.stroke();

        ctx.strokeStyle = `rgba(255,255,255,${(light * 0.65).toFixed(3)})`;
        ctx.lineWidth = sr * 0.065;
        ctx.stroke();

        ctx.strokeStyle = `rgba(255,255,255,${light.toFixed(3)})`;
        ctx.lineWidth = sr * 0.03;
        ctx.stroke();
      }
      ctx.restore();
    }
  }

  _drawShieldHexGrid(ctx, sx, sy, sr, pxUnit, tint, strength, activeImpacts, viewScale) {
    const hexSize = 13.5 * pxUnit;
    if (hexSize < 3) return;
    const rowStep = hexSize * 0.85;
    const minRow = Math.floor((sy - sr) / rowStep) - 1;
    const maxRow = Math.ceil((sy + sr) / rowStep) + 1;
    const minCol = Math.floor((sx - sr) / hexSize) - 1;
    const maxCol = Math.ceil((sx + sr) / hexSize) + 1;

    ctx.lineWidth = Math.max(0.75, 0.9 * pxUnit);
    for (let row = minRow; row <= maxRow; row++) {
      const rowOff = (row & 1) ? hexSize * 0.25 : -hexSize * 0.25;
      const hy = row * rowStep;
      for (let col = minCol; col <= maxCol; col++) {
        const hx = col * hexSize + rowOff;
        const dist = Math.hypot(hx - sx, hy - sy);
        if (dist >= sr) continue;
        const edgeScale = Math.max(0, Math.min(1, (sr - dist) / (hexSize * 0.55)));
        const half = hexSize * 0.5 * edgeScale;
        if (half < 1.2) continue;

        let ripple = 0;
        for (const imp of activeImpacts) {
          const age = Number(imp.age) || 0;
          const dx = Number(imp.dx ?? imp.offset?.[0] ?? imp.x ?? 0) * viewScale;
          const dy = Number(imp.dy ?? imp.offset?.[1] ?? imp.y ?? 0) * viewScale;
          const waveDist = Math.hypot(hx - (sx + dx), hy - (sy + dy));
          const waveFront = age * hexSize * 0.65;
          if (Math.abs(waveDist - waveFront) < hexSize * 0.95) {
            ripple = Math.max(ripple, 1 - age / 12.0);
          }
        }
        if (ripple <= 0.02) continue;

        ctx.beginPath();
        for (let k = 0; k < 6; k++) {
          const a = (k / 6) * Math.PI * 2;
          const px = hx + Math.sin(a) * half;
          const py = hy + Math.cos(a) * half;
          if (k === 0) ctx.moveTo(px, py);
          else ctx.lineTo(px, py);
        }
        ctx.closePath();
        ctx.fillStyle = hexToRgba(tint, 0.30 * ripple * strength);
        ctx.fill();
        ctx.strokeStyle = `rgba(255,255,255,${(0.55 * ripple * strength).toFixed(3)})`;
        ctx.stroke();
      }
    }
  }

  /**
   * El Toro charging horn highlight + ghost charge trails.
   */
  drawToroTrails(ctx, snap, ox, oy, viewScale) {
    if (!Array.isArray(snap.toro_trails) || snap.toro_trails.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);

    for (let i = snap.toro_trails.length - 1; i >= 0; i--) {
      const tr = snap.toro_trails[i];
      const alpha =
        tr.alpha !== undefined
          ? Math.max(0, Math.min(1, Number(tr.alpha))) * 0.44
          : Math.max(0, (108 - (Number(tr.age) || 0) * 23) / 255);
      if (alpha <= 0.01) continue;
      const owner = Number(tr.owner) || 0;
      const rgb = getTeamColors(owner, aiMask, isTeam2v2).energy;

      const corners = Array.isArray(tr.corners) ? tr.corners.map(pt).filter(Boolean) : [];
      if (corners.length === 4) {
        const [a, b, c, d] = corners;
        const angleDeg = (Math.atan2(d.y - a.y, d.x - a.x) * 180) / Math.PI;
        ctx.save();
        for (const [back, front, side] of [
          [a, b, -1],
          [d, c, 1],
        ]) {
          const s1 = localPt(front.x, front.y, angleDeg, unit, 2.8 * side, 0);
          const s2 = localPt(front.x, front.y, angleDeg, unit, 0, -2.4);
          ctx.beginPath();
          ctx.moveTo(ox + back.x * viewScale, oy + back.y * viewScale);
          ctx.lineTo(ox + s1.x * viewScale, oy + s1.y * viewScale);
          ctx.lineTo(ox + s2.x * viewScale, oy + s2.y * viewScale);
          ctx.closePath();
          ctx.fillStyle = hexToRgba(rgb, alpha);
          ctx.fill();

          ctx.beginPath();
          ctx.moveTo(ox + back.x * viewScale, oy + back.y * viewScale);
          ctx.lineTo(ox + front.x * viewScale, oy + front.y * viewScale);
          ctx.strokeStyle = `rgba(255,255,255,${alpha.toFixed(3)})`;
          ctx.lineWidth = Math.max(1.0, 0.85 * unit * viewScale);
          ctx.lineCap = 'round';
          ctx.stroke();
        }
        ctx.restore();
      } else if (tr.x !== undefined && tr.y !== undefined) {
        const sx = ox + Number(tr.x) * viewScale;
        const sy = oy + Number(tr.y) * viewScale;
        ctx.save();
        ctx.translate(sx, sy);
        ctx.rotate(((Number(tr.angle) || 0) * Math.PI) / 180);
        ctx.fillStyle = hexToRgba(rgb, alpha);
        ctx.fillRect(-6 * unit * viewScale, -9 * unit * viewScale, 12 * unit * viewScale, 18 * unit * viewScale);
        ctx.restore();
      }
    }
  }

  drawToroHighlight(ctx, ox, oy, x, y, angleDeg, unit, viewScale) {
    const pulse = 0.22 + 0.34 * Math.abs(Math.sin(this.timeSec * 24));
    for (const side of [-1, 1]) {
      const tip = localPt(x, y, angleDeg, unit, side * 4.1, -12.2);
      const sx = ox + tip.x * viewScale;
      const sy = oy + tip.y * viewScale;
      const r = 1.9 * unit * viewScale;
      const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, r);
      grad.addColorStop(0, `rgba(255,255,255,${pulse.toFixed(3)})`);
      grad.addColorStop(0.5, `rgba(255,255,255,${(pulse * 0.5).toFixed(3)})`);
      grad.addColorStop(1, 'rgba(255,255,255,0)');
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(sx, sy, r, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  /**
   * 90-degree 3-band radial radar wave cone for RC Missile (matches DefineSprite_266_rCSignal.as).
   */
  drawRemoteWaves(ctx, snap, ox, oy, viewScale, tankPoses) {
    if (!Array.isArray(snap.remote_signals) || snap.remote_signals.length === 0) return;
    const unit = (Number(snap.scale) || 50) / 50.0;
    const aiMask = Number(snap.ai_mask) || 0;
    const isTeam2v2 = Boolean(snap.team_2v2);

    for (const sig of snap.remote_signals) {
      const owner = Number(sig.owner) || 0;
      const rgb = getTeamColors(owner, aiMask, isTeam2v2).energy;
      const pose = tankPoses.get(owner);
      const fromX = pose ? pose.x : Number(sig.x ?? sig.source?.[0] ?? 0);
      const fromY = pose ? pose.y : Number(sig.y ?? sig.source?.[1] ?? 0);

      let angleRad;
      let coneRadius = 36 * unit;
      if (sig.tx !== undefined && sig.ty !== undefined) {
        const tx = Number(sig.tx);
        const ty = Number(sig.ty);
        angleRad = Math.atan2(ty - fromY, tx - fromX);
        coneRadius = Math.max(
          12 * unit,
          Math.min(Number(sig.diameter || 90) * 0.55, Math.hypot(tx - fromX, ty - fromY))
        );
      } else if (sig.target) {
        const tp = pt(sig.target);
        angleRad = Math.atan2(tp.y - fromY, tp.x - fromX);
        coneRadius = Math.max(12 * unit, Math.min(Number(sig.diameter || 90) * 0.55, Math.hypot(tp.x - fromX, tp.y - fromY)));
      } else {
        // sig.angle in degrees (0 = up or standard heading)
        angleRad = ((Number(sig.angle) || 0) - 90) * (Math.PI / 180);
      }

      const sx = ox + fromX * viewScale;
      const sy = oy + fromY * viewScale;
      const sr = coneRadius * viewScale;
      const phase = ((Number(sig.phase) || 0) % 1 + 1) % 1;
      const halfAngle = Math.PI / 4;

      ctx.save();
      ctx.beginPath();
      ctx.moveTo(sx, sy);
      ctx.arc(sx, sy, sr, angleRad - halfAngle, angleRad + halfAngle);
      ctx.closePath();

      const bands = [0, 1 / 3, 2 / 3].map((off) => (phase + off) % 1).sort((a, b) => a - b);
      const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
      grad.addColorStop(0, hexToRgba(rgb, 0));
      for (const p of bands) {
        const centerT = 0.08 + 0.84 * p;
        const low = Math.max(0.01, centerT - 0.06);
        const high = Math.min(0.99, centerT + 0.06);
        const peakAlpha = 0.8 * (1 - p * 0.72);
        grad.addColorStop(low, hexToRgba(rgb, 0));
        grad.addColorStop(centerT, hexToRgba(rgb, peakAlpha));
        grad.addColorStop(high, hexToRgba(rgb, 0));
      }
      grad.addColorStop(1, hexToRgba(rgb, 0));
      ctx.fillStyle = grad;
      ctx.fill();
      ctx.restore();
    }
  }

  /**
   * Pulsing radial warning ring when a mine has triggered its detonation countdown.
   */
  drawMineWarning(ctx, mine, ox, oy, unit, aiMask, viewScale, isTeam2v2 = false) {
    const countdown = mine.countdown ?? mine.detonation_left;
    if (countdown === null || countdown === undefined || countdown < 0) return;
    const opacity = mine.opacity !== undefined ? Number(mine.opacity) : 1.0;
    if (opacity <= 0.01) return;

    const maxTicks = 15;
    const pulse = Math.max(0, Math.min(1, (maxTicks - Math.min(maxTicks, Number(countdown))) / maxTicks));
    const rgb = getTeamColors(mine.owner, aiMask, isTeam2v2).energy;
    const sx = ox + mine.x * viewScale;
    const sy = oy + mine.y * viewScale;
    const sr = (8 + 4 * pulse) * unit * viewScale;
    const a = opacity * (0.2 + 0.52 * pulse);

    ctx.save();
    const grad = ctx.createRadialGradient(sx, sy, 0, sx, sy, sr);
    grad.addColorStop(0, hexToRgba(rgb, a * 0.33));
    grad.addColorStop(0.6, hexToRgba(rgb, 0));
    grad.addColorStop(0.84, hexToRgba(rgb, a));
    grad.addColorStop(1, hexToRgba(rgb, 0));
    ctx.fillStyle = grad;
    ctx.beginPath();
    ctx.arc(sx, sy, sr, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  }
}
