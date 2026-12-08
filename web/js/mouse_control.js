// Pure 4399 v4.0 / Classic v4.03 Authentic Mouse Control (`mouseTank`) + Scope Reticle
// Ported 1:1 from original `Assets/GameTank.swf` (`settingsUseNewMouseControl = true`)
// and `rCMissile` mouse guidance. Outputs standard 5-bit TankInput so it works
// deterministically across Local 1P/3P, Online Rooms, Brawl, and Replay Endgame Takeover.

const BIT_FWD = 1 << 0;
const BIT_BACK = 1 << 1;
const BIT_LEFT = 1 << 2;
const BIT_RIGHT = 1 << 3;
const BIT_FIRE = 1 << 4;

const STORAGE_KEY = 'tt4399_mouse_ctrl_v1';

// Exact constants from original GameTank.swf (Flash stage coords == tank_core world coords)
const DEADZONE_RADIUS = 60.0;
const REVERSE_ZONE_RADIUS = 120.0;
const TURN_SPEED_DEG = 10.0;
const TURN_DEADZONE_DEG = TURN_SPEED_DEG - 1.0; // 9 deg
const THROTTLE_CONE_DEG = 45.0;
const REMOTE_TURN_SPEED_DEG = 15.0;

function normalizeSigned180(deg) {
  let a = ((Number(deg) || 0) % 360 + 540) % 360 - 180;
  if (a <= -180) a += 360;
  return a;
}

export class MouseControl4399 {
  constructor(canvas, opts = {}) {
    this.canvas = canvas;
    this.isModalOpen = opts.isModalOpen || (() => false);
    this.getLayout = opts.getLayout || (() => null);

    this.p1Enabled = this._loadSavedEnabled();
    this.pointerActive = false;
    this.cssX = 0;
    this.cssY = 0;
    this.mouseDown = false;
    this.clickFirePending = false;
    this.cursorHidden = false;

    this._bindEvents();
  }

  _loadSavedEnabled() {
    try {
      return localStorage.getItem(STORAGE_KEY) === '1';
    } catch (_) {
      return false;
    }
  }

  setP1Enabled(enabled) {
    this.p1Enabled = Boolean(enabled);
    try {
      localStorage.setItem(STORAGE_KEY, this.p1Enabled ? '1' : '0');
    } catch (_) {}
    if (!this.p1Enabled) {
      this.mouseDown = false;
      this.clickFirePending = false;
    }
  }

  toggleP1Enabled() {
    this.setP1Enabled(!this.p1Enabled);
    return this.p1Enabled;
  }

  _updateCoordsFromEvent(e) {
    if (!this.canvas) return;
    const rect = this.canvas.getBoundingClientRect();
    this.cssX = e.clientX - rect.left;
    this.cssY = e.clientY - rect.top;
    this.pointerActive =
      e.clientX >= rect.left &&
      e.clientX <= rect.right &&
      e.clientY >= rect.top &&
      e.clientY <= rect.bottom;
  }

  _bindEvents() {
    if (!this.canvas) return;

    window.addEventListener('mousemove', (e) => {
      this._updateCoordsFromEvent(e);
    }, { passive: true });

    this.canvas.addEventListener('mousedown', (e) => {
      if (e.button !== 0) return;
      if (this.isModalOpen()) return;
      this._updateCoordsFromEvent(e);
      this.mouseDown = true;
      this.clickFirePending = true;
    });

    window.addEventListener('mouseup', (e) => {
      if (e.button === 0) {
        this.mouseDown = false;
      }
    });

    this.canvas.addEventListener('mouseleave', () => {
      this.pointerActive = false;
    });

    window.addEventListener('blur', () => {
      this.mouseDown = false;
      this.clickFirePending = false;
      this.pointerActive = false;
    });
  }

  /**
   * Convert current CSS mouse coordinates to exact Flash / tank_core world coordinates.
   */
  getWorldMouse(layout) {
    if (!layout || !layout.viewScale || !this.pointerActive) return null;
    return {
      x: (this.cssX - layout.ox) / layout.viewScale,
      y: (this.cssY - layout.oy) / layout.viewScale,
    };
  }

  /**
   * Sync OS cursor visibility on the canvas (hidden when authentic 4399 reticle is active).
   */
  syncCanvasCursor(activeForAnySlot) {
    if (!this.canvas) return;
    const shouldHide = Boolean(activeForAnySlot && this.pointerActive && !this.isModalOpen());
    if (shouldHide !== this.cursorHidden) {
      this.cursorHidden = shouldHide;
      this.canvas.classList.toggle('mouse-reticle-active', shouldHide);
    }
  }

  /**
   * Sample exact 4399 v4.0 / Classic v4.03 New Mouse Control input bitmask for `slot`.
   * Matches GameTank.swf lines 2743-3085 and rCMissile mouse guidance.
   */
  sampleSlot(snap, slot, layout) {
    if (!snap || !snap.valid || !layout || this.isModalOpen()) return 0;
    const world = this.getWorldMouse(layout);
    if (!world) return 0;

    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const tank = tanks.find((t) => t.id === slot);
    if (!tank || !tank.alive) {
      this.clickFirePending = false;
      return 0;
    }

    let bits = 0;
    if (this.mouseDown || this.clickFirePending) {
      bits |= BIT_FIRE;
      this.clickFirePending = false;
    }

    // Check if the mouseTank is currently steering an active Remote Control Missile!
    const remoteMissile = Array.isArray(snap.projectiles)
      ? snap.projectiles.find((p) => p.owner === slot && String(p.kind || '').toLowerCase() === 'remote')
      : null;

    if (remoteMissile) {
      const dx = world.x - Number(remoteMissile.x);
      const dy = world.y - Number(remoteMissile.y);
      if (Math.hypot(dx, dy) > 2.0) {
        const curRot = normalizeSigned180(remoteMissile.angle);
        const rawDeg = normalizeSigned180((Math.atan2(dy, dx) * 180) / Math.PI + 90);
        let delta = rawDeg - curRot;
        if (delta > 180) delta -= 360;
        if (delta < -180) delta += 360;
        if (delta > REMOTE_TURN_SPEED_DEG * 0.5) bits |= BIT_RIGHT;
        else if (delta < -REMOTE_TURN_SPEED_DEG * 0.5) bits |= BIT_LEFT;
      }
      return bits;
    }

    // Exact GameTank.swf `settingsUseNewMouseControl == true` algorithm:
    const dx = world.x - Number(tank.x);
    const dy = world.y - Number(tank.y);
    const deltaLength = Math.hypot(dx, dy);

    const curRot = normalizeSigned180(tank.angle);
    let targetRot;
    if (dx !== 0) {
      targetRot = (dx > 0 ? 90 : -90) + (Math.atan(dy / dx) * 180) / Math.PI;
    } else if (dy > 0) {
      targetRot = 180;
    } else if (dy < 0) {
      targetRot = 0;
    } else {
      targetRot = curRot;
    }

    // Quantize to exact 10-degree turnSpeed steps (GameTank.swf L2829-2840)
    targetRot = Math.round(targetRot / TURN_SPEED_DEG) * TURN_SPEED_DEG;

    // Smart reverse inside 120px when target is behind tank (90 < |diff| < 270)
    let reverseMode = false;
    const canReverse = deltaLength < REVERSE_ZONE_RADIUS;
    if (canReverse && Math.abs(targetRot - curRot) > 90 && Math.abs(targetRot - curRot) < 270) {
      reverseMode = true;
      targetRot += 180;
      if (targetRot > 180) targetRot -= 360;
    }

    // ±180 seam normalization (GameTank.swf L2883-2907)
    if ((targetRot === 180 && curRot < 0) || (targetRot === -180 && curRot > 0)) {
      targetRot = -targetRot;
    }

    // Turn decision with turnSpeed - 1 = 9 deg threshold (GameTank.swf L2908-2967)
    if (targetRot > curRot + TURN_DEADZONE_DEG) {
      if (Math.abs(targetRot - curRot) > 180) bits |= BIT_LEFT;
      else bits |= BIT_RIGHT;
    } else if (targetRot < curRot - TURN_DEADZONE_DEG) {
      if (Math.abs(targetRot - curRot) > 180) bits |= BIT_RIGHT;
      else bits |= BIT_LEFT;
    }

    // Throttle decision: move when outside 60px deadzone and within 45 deg cone (GameTank.swf L3046-3084)
    const angleDiffAbs = Math.abs(targetRot - curRot);
    if (deltaLength > DEADZONE_RADIUS && (angleDiffAbs < THROTTLE_CONE_DEG || angleDiffAbs > 360 - THROTTLE_CONE_DEG)) {
      bits |= reverseMode ? BIT_BACK : BIT_FWD;
    }

    return bits;
  }

  /**
   * Draw authentic 4399 `scopeCross` (cursor crosshair) + `scopeCircle` (60px tethered circle,
   * frame 1 <= 120px smart-reverse, frame 2 > 120px forward-chase).
   * Uses original 4399 PNG sprites (`effects/scope_cross.png`, `effects/scope_circle.png`,
   * `effects/scope_circle_active.png`) when loaded, with crisp vector fallback.
   */
  drawScope(ctx, snap, layout, tankPoses, controlledSlot, teamColorHex = '#111111', sprites = null) {
    if (!snap || !snap.valid || !layout || this.isModalOpen()) return;
    const world = this.getWorldMouse(layout);
    if (!world) return;

    const { ox, oy, viewScale } = layout;
    const tanks = Array.isArray(snap.tanks) ? snap.tanks : [];
    const tank = tanks.find((t) => t.id === controlledSlot);
    const alive = Boolean(tank && tank.alive);
    const pose = tankPoses && tankPoses.get(controlledSlot);
    const tx = pose ? pose.x : tank ? Number(tank.x) : world.x;
    const ty = pose ? pose.y : tank ? Number(tank.y) : world.y;

    const dx = world.x - tx;
    const dy = world.y - ty;
    const deltaLength = Math.hypot(dx, dy);

    // Exact GameTank.swf L2621-2679: scopeCircle clamped at 60px from tank when alive & > 60px
    let circleWorldX = world.x;
    let circleWorldY = world.y;
    if (alive && deltaLength > DEADZONE_RADIUS) {
      circleWorldX = tx + (dx / deltaLength) * DEADZONE_RADIUS;
      circleWorldY = ty + (dy / deltaLength) * DEADZONE_RADIUS;
    }

    const crossSx = ox + world.x * viewScale;
    const crossSy = oy + world.y * viewScale;
    const circSx = ox + circleWorldX * viewScale;
    const circSy = oy + circleWorldY * viewScale;
    const isOuterForwardMode = alive && deltaLength > REVERSE_ZONE_RADIUS;

    ctx.save();

    // Subtle tether line between clamped scopeCircle and scopeCross when stretched past 60px
    if (alive && deltaLength > DEADZONE_RADIUS) {
      ctx.strokeStyle = 'rgba(30, 35, 43, 0.22)';
      ctx.lineWidth = Math.max(1, 1.1 * viewScale);
      ctx.setLineDash([4 * viewScale, 4 * viewScale]);
      ctx.beginPath();
      ctx.moveTo(circSx, circSy);
      ctx.lineTo(crossSx, crossSy);
      ctx.stroke();
      ctx.setLineDash([]);
    }

    // Prefer original 4399 PNG scope sprites when available & sprites enabled
    let drewCircleSprite = false;
    let drewCrossSprite = false;
    if (sprites && sprites.enabled && typeof sprites.getStatic === 'function' && typeof sprites.drawSprite === 'function') {
      const circleKey = isOuterForwardMode ? 'effects/scope_circle_active.png' : 'effects/scope_circle.png';
      const circleSpr = sprites.getStatic(circleKey);
      if (circleSpr) {
        drewCircleSprite = sprites.drawSprite(
          ctx,
          circleSpr,
          ox,
          oy,
          circleWorldX,
          circleWorldY,
          0,
          1.0,
          viewScale,
          1.0
        );
      }
      const crossSpr = sprites.getStatic('effects/scope_cross.png');
      if (crossSpr) {
        drewCrossSprite = sprites.drawSprite(
          ctx,
          crossSpr,
          ox,
          oy,
          world.x,
          world.y,
          0,
          1.0,
          viewScale,
          1.0
        );
      }
    }

    if (!drewCircleSprite) {
      const circR = Math.max(5.5, 6.8 * viewScale);
      ctx.strokeStyle = isOuterForwardMode ? teamColorHex : 'rgba(24, 28, 36, 0.85)';
      ctx.lineWidth = Math.max(1.4, (isOuterForwardMode ? 2.0 : 1.5) * viewScale);
      ctx.beginPath();
      ctx.arc(circSx, circSy, circR, 0, Math.PI * 2);
      ctx.stroke();

      if (isOuterForwardMode) {
        ctx.fillStyle = teamColorHex;
        ctx.globalAlpha = 0.18;
        ctx.beginPath();
        ctx.arc(circSx, circSy, circR, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 0.9;
        ctx.beginPath();
        ctx.arc(circSx, circSy, Math.max(2, 2.2 * viewScale), 0, Math.PI * 2);
        ctx.fill();
      }
    }

    if (!drewCrossSprite) {
      const arm = Math.max(6, 7.5 * viewScale);
      const gap = Math.max(2.2, 2.8 * viewScale);
      ctx.globalAlpha = 1.0;
      ctx.strokeStyle = 'rgba(255, 255, 255, 0.88)';
      ctx.lineWidth = Math.max(2.8, 3.2 * viewScale);
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.moveTo(crossSx - arm, crossSy); ctx.lineTo(crossSx - gap, crossSy);
      ctx.moveTo(crossSx + gap, crossSy); ctx.lineTo(crossSx + arm, crossSy);
      ctx.moveTo(crossSx, crossSy - arm); ctx.lineTo(crossSx, crossSy - gap);
      ctx.moveTo(crossSx, crossSy + gap); ctx.lineTo(crossSx, crossSy + arm);
      ctx.stroke();

      ctx.strokeStyle = '#14171F';
      ctx.lineWidth = Math.max(1.3, 1.5 * viewScale);
      ctx.beginPath();
      ctx.moveTo(crossSx - arm, crossSy); ctx.lineTo(crossSx - gap, crossSy);
      ctx.moveTo(crossSx + gap, crossSy); ctx.lineTo(crossSx + arm, crossSy);
      ctx.moveTo(crossSx, crossSy - arm); ctx.lineTo(crossSx, crossSy - gap);
      ctx.moveTo(crossSx, crossSy + gap); ctx.lineTo(crossSx, crossSy + arm);
      ctx.stroke();

      ctx.fillStyle = teamColorHex;
      ctx.beginPath();
      ctx.arc(crossSx, crossSy, Math.max(1.4, 1.5 * viewScale), 0, Math.PI * 2);
      ctx.fill();
    }

    ctx.restore();
  }
}
