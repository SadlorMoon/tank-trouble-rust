// Pure 4399 v4.0 Interactive Custom Map Editor Modal
// Grid sizes 3..15 x 3..12, click interior edges to toggle walls, place Spawns / No-Crate cells,
// Quick presets (全通 / 全墙 / 对称生成), live BFS connectivity check, "本地试玩" & "导出 map.json".

function clampInt(v, lo, hi, fallback) {
  const n = Math.trunc(Number(v));
  if (!Number.isFinite(n)) return fallback;
  return n < lo ? lo : n > hi ? hi : n;
}

function slugifyId(raw) {
  const s = String(raw || '')
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, '_')
    .replace(/^[_-]+|[_-]+$/g, '')
    .slice(0, 32);
  return s || 'custom_arena';
}

export class MapEditor {
  constructor(opts = {}) {
    this.onPlayLocal = opts.onPlayLocal || null; // (jsonString, mapObj) => Promise|boolean
    this.onToast = opts.onToast || null;
    this.audio = opts.audio || null;

    this.isOpen = false;
    this.width = 7;
    this.height = 5;
    this.mode = 'wall'; // 'wall' | 'spawn' | 'no_crate'
    this.mapName = '自定义竞技场';

    // Open passages stored as Sets:
    // hPassages: vertical edge between (x, y) and (x + 1, y), key `${x},${y}` for x in 0..w-2, y in 0..h-1
    // vPassages: horizontal edge between (x, y) and (x, y + 1), key `${x},${y}` for x in 0..w-1, y in 0..h-2
    this.hPassages = new Set();
    this.vPassages = new Set();
    this.spawns = []; // Array<[x, y]>
    this.noCrateCells = new Set(); // Set<`${x},${y}`>

    this.hoverEdge = null; // { dir: 'h'|'v', x, y }
    this.hoverCell = null; // { x, y }
    this.layout = { ox: 20, oy: 20, cellSize: 48 };
    this.reachable = new Set();
    this.isConnected = true;

    this._dom = null;
    this._generateSymmetric();
  }

  _ensureDom() {
    if (this._dom) return this._dom;
    const modal = document.getElementById('mapEditorModal');
    if (!modal) return null;

    const byId = (id) => document.getElementById(id);
    this._dom = {
      modal,
      backdrop: byId('mapEditorBackdrop'),
      btnClose: byId('btnCloseMapEditor'),
      nameInput: byId('mapEditorName'),
      widthInput: byId('mapEditorWidth'),
      heightInput: byId('mapEditorHeight'),
      modeBtns: Array.from(modal.querySelectorAll('[data-editor-mode]')),
      btnOpenAll: byId('btnMapOpenAll'),
      btnWallAll: byId('btnMapWallAll'),
      btnSymmetric: byId('btnMapSymmetric'),
      bfsBadge: byId('mapEditorBfsBadge'),
      canvas: byId('mapEditorCanvas'),
      btnPlayLocal: byId('btnMapPlayLocal'),
      btnExport: byId('btnMapExport'),
      statsText: byId('mapEditorStats'),
    };

    this._bindEvents();
    return this._dom;
  }

  _bindEvents() {
    const d = this._dom;
    if (!d) return;

    const close = () => {
      this.audio?.playUiClick?.();
      this.close();
    };
    d.btnClose?.addEventListener('click', close);
    d.backdrop?.addEventListener('click', close);

    d.nameInput?.addEventListener('input', () => {
      this.mapName = d.nameInput.value.trim() || '自定义竞技场';
    });

    const onDimChange = () => {
      const w = clampInt(d.widthInput?.value, 3, 15, this.width);
      const h = clampInt(d.heightInput?.value, 3, 12, this.height);
      if (d.widthInput) d.widthInput.value = String(w);
      if (d.heightInput) d.heightInput.value = String(h);
      if (w !== this.width || h !== this.height) {
        this.width = w;
        this.height = h;
        this._generateSymmetric();
        this.render();
      }
    };
    d.widthInput?.addEventListener('change', onDimChange);
    d.heightInput?.addEventListener('change', onDimChange);

    for (const btn of d.modeBtns) {
      btn.addEventListener('click', () => {
        this.audio?.playUiClick?.();
        const m = btn.dataset.editorMode;
        if (m === 'wall' || m === 'spawn' || m === 'no_crate') {
          this.mode = m;
          this._syncModeButtons();
          this.render();
        }
      });
    }

    d.btnOpenAll?.addEventListener('click', () => {
      this.audio?.playUiClick?.();
      this._setAllPassages(true);
      this.render();
    });

    d.btnWallAll?.addEventListener('click', () => {
      this.audio?.playUiClick?.();
      this._setAllPassages(false);
      this.render();
    });

    d.btnSymmetric?.addEventListener('click', () => {
      this.audio?.playUiClick?.();
      this._generateSymmetric();
      this.render();
    });

    d.btnPlayLocal?.addEventListener('click', async () => {
      this.audio?.playUiClick?.();
      this._recomputeConnectivity();
      if (!this.isConnected) {
        this.onToast?.('地图尚未全连通，请先打通所有红色隔离区域', 'warn', 2400);
        return;
      }
      const mapObj = this.toMapObject();
      const jsonStr = JSON.stringify(mapObj, null, 2);
      if (this.onPlayLocal) {
        const ok = await this.onPlayLocal(jsonStr, mapObj);
        if (ok !== false) {
          this.close();
        }
      }
    });

    d.btnExport?.addEventListener('click', () => {
      this.audio?.playUiClick?.();
      this._recomputeConnectivity();
      if (!this.isConnected) {
        this.onToast?.('警告：地图尚未全连通，建议打通后再放入 mods/maps/', 'warn', 2600);
      }
      this.exportJson();
    });

    const canvas = d.canvas;
    if (canvas) {
      const getLocalPoint = (ev) => {
        const rect = canvas.getBoundingClientRect();
        return {
          x: ev.clientX - rect.left,
          y: ev.clientY - rect.top,
        };
      };

      canvas.addEventListener('pointermove', (ev) => {
        const p = getLocalPoint(ev);
        this._updateHover(p.x, p.y);
        this.render();
      });

      canvas.addEventListener('pointerleave', () => {
        this.hoverEdge = null;
        this.hoverCell = null;
        this.render();
      });

      canvas.addEventListener('pointerdown', (ev) => {
        if (ev.button !== 0 && ev.pointerType === 'mouse') return;
        const p = getLocalPoint(ev);
        this._handleCanvasClick(p.x, p.y);
        ev.preventDefault();
      });
    }
  }

  open() {
    const d = this._ensureDom();
    if (!d) return;
    this.isOpen = true;
    d.modal.classList.remove('hidden');
    if (d.nameInput) d.nameInput.value = this.mapName;
    if (d.widthInput) d.widthInput.value = String(this.width);
    if (d.heightInput) d.heightInput.value = String(this.height);
    this._syncModeButtons();
    this._recomputeConnectivity();
    requestAnimationFrame(() => this.render());
  }

  close() {
    this.isOpen = false;
    this._dom?.modal?.classList.add('hidden');
  }

  _syncModeButtons() {
    if (!this._dom) return;
    for (const btn of this._dom.modeBtns) {
      const active = btn.dataset.editorMode === this.mode;
      btn.classList.toggle('selected-preset', active);
      btn.setAttribute('aria-pressed', String(active));
    }
  }

  _setAllPassages(open) {
    this.hPassages.clear();
    this.vPassages.clear();
    if (open) {
      for (let y = 0; y < this.height; y++) {
        for (let x = 0; x < this.width - 1; x++) {
          this.hPassages.add(`${x},${y}`);
        }
      }
      for (let y = 0; y < this.height - 1; y++) {
        for (let x = 0; x < this.width; x++) {
          this.vPassages.add(`${x},${y}`);
        }
      }
    }
    this._recomputeConnectivity();
  }

  /**
   * Generates a guaranteed-connected 4-way symmetric tactical arena with balanced cover & corner spawns.
   */
  _generateSymmetric() {
    const w = this.width;
    const h = this.height;
    this._setAllPassages(true);

    // Add symmetric cover walls (mirroring horizontally & vertically) while maintaining connectivity!
    const tryAddSymmetricWall = (dir, x, y) => {
      const candidates = [];
      if (dir === 'h') {
        const mx = w - 2 - x;
        const my = h - 1 - y;
        candidates.push([x, y], [mx, y], [x, my], [mx, my]);
      } else {
        const mx = w - 1 - x;
        const my = h - 2 - y;
        candidates.push([x, y], [mx, y], [x, my], [mx, my]);
      }
      const set = dir === 'h' ? this.hPassages : this.vPassages;
      const removed = [];
      for (const [cx, cy] of candidates) {
        const k = `${cx},${cy}`;
        if (set.has(k)) {
          set.delete(k);
          removed.push(k);
        }
      }
      this._recomputeConnectivity();
      if (!this.isConnected) {
        for (const k of removed) set.add(k);
        this._recomputeConnectivity();
      }
    };

    const halfW = Math.ceil((w - 1) / 2);
    const halfH = Math.ceil((h - 1) / 2);
    const totalAttempts = Math.max(4, Math.floor((w * h) * 0.42));
    for (let i = 0; i < totalAttempts; i++) {
      const dir = Math.random() < 0.5 ? 'h' : 'v';
      if (dir === 'h' && w > 1) {
        const x = Math.floor(Math.random() * halfW);
        const y = Math.floor(Math.random() * Math.ceil(h / 2));
        tryAddSymmetricWall('h', x, y);
      } else if (dir === 'v' && h > 1) {
        const x = Math.floor(Math.random() * Math.ceil(w / 2));
        const y = Math.floor(Math.random() * halfH);
        tryAddSymmetricWall('v', x, y);
      }
    }

    // Default balanced corner + edge-center spawns
    const midX = Math.floor(w / 2);
    const midY = Math.floor(h / 2);
    const rawSpawns = [
      [0, 0],
      [w - 1, h - 1],
      [w - 1, 0],
      [0, h - 1],
      [midX, 0],
      [midX, h - 1],
      [0, midY],
      [w - 1, midY],
    ];
    const seen = new Set();
    this.spawns = [];
    for (const [sx, sy] of rawSpawns) {
      const k = `${sx},${sy}`;
      if (!seen.has(k)) {
        seen.add(k);
        this.spawns.push([sx, sy]);
      }
    }

    // Protect the 4 corners from crate clutter
    this.noCrateCells.clear();
    this.noCrateCells.add('0,0');
    this.noCrateCells.add(`${w - 1},0`);
    this.noCrateCells.add(`0,${h - 1}`);
    this.noCrateCells.add(`${w - 1},${h - 1}`);

    this._recomputeConnectivity();
  }

  _recomputeConnectivity() {
    const w = this.width;
    const h = this.height;
    const visited = new Set();
    const queue = [[0, 0]];
    visited.add('0,0');

    let qi = 0;
    while (qi < queue.length) {
      const [x, y] = queue[qi++];
      // Right: (x, y) <-> (x+1, y)
      if (x + 1 < w && this.hPassages.has(`${x},${y}`)) {
        const k = `${x + 1},${y}`;
        if (!visited.has(k)) {
          visited.add(k);
          queue.push([x + 1, y]);
        }
      }
      // Left: (x-1, y) <-> (x, y)
      if (x > 0 && this.hPassages.has(`${x - 1},${y}`)) {
        const k = `${x - 1},${y}`;
        if (!visited.has(k)) {
          visited.add(k);
          queue.push([x - 1, y]);
        }
      }
      // Down: (x, y) <-> (x, y+1)
      if (y + 1 < h && this.vPassages.has(`${x},${y}`)) {
        const k = `${x},${y + 1}`;
        if (!visited.has(k)) {
          visited.add(k);
          queue.push([x, y + 1]);
        }
      }
      // Up: (x, y-1) <-> (x, y)
      if (y > 0 && this.vPassages.has(`${x},${y - 1}`)) {
        const k = `${x},${y - 1}`;
        if (!visited.has(k)) {
          visited.add(k);
          queue.push([x, y - 1]);
        }
      }
    }

    this.reachable = visited;
    const total = w * h;
    this.isConnected = visited.size === total;

    if (this._dom?.bfsBadge) {
      if (this.isConnected) {
        this._dom.bfsBadge.textContent = `✓ 全图连通 (${total}/${total} 格)`;
        this._dom.bfsBadge.className = 'status-badge ok';
      } else {
        this._dom.bfsBadge.textContent = `✗ 未全连通 (${visited.size}/${total} 格)`;
        this._dom.bfsBadge.className = 'status-badge warn';
      }
    }
    if (this._dom?.btnPlayLocal) {
      this._dom.btnPlayLocal.disabled = !this.isConnected;
    }
    if (this._dom?.statsText) {
      const totalEdges = (w - 1) * h + w * (h - 1);
      const openEdges = this.hPassages.size + this.vPassages.size;
      const wallEdges = totalEdges - openEdges;
      this._dom.statsText.textContent = `内墙 ${wallEdges} 道 · 出生点 ${this.spawns.length} 个 · 禁箱格 ${this.noCrateCells.size} 格`;
    }
  }

  _hitTest(px, py) {
    const { ox, oy, cellSize } = this.layout;
    const w = this.width;
    const h = this.height;
    const gx = (px - ox) / cellSize;
    const gy = (py - oy) / cellSize;

    const inGrid = gx >= -0.2 && gx <= w + 0.2 && gy >= -0.2 && gy <= h + 0.2;
    if (!inGrid) return { edge: null, cell: null };

    const cx = Math.floor(gx);
    const cy = Math.floor(gy);
    const cell = cx >= 0 && cx < w && cy >= 0 && cy < h ? { x: cx, y: cy } : null;

    // Find closest interior grid edge (within 0.28 * cellSize)
    let bestEdge = null;
    let bestDist = cellSize * 0.28;

    // Vertical interior edges between (x, y) and (x+1, y)
    for (let x = 0; x < w - 1; x++) {
      const ex = ox + (x + 1) * cellSize;
      const dx = Math.abs(px - ex);
      if (dx > bestDist) continue;
      const yIdx = Math.floor((py - oy) / cellSize);
      if (yIdx >= 0 && yIdx < h) {
        bestDist = dx;
        bestEdge = { dir: 'h', x, y: yIdx };
      }
    }

    // Horizontal interior edges between (x, y) and (x, y+1)
    for (let y = 0; y < h - 1; y++) {
      const ey = oy + (y + 1) * cellSize;
      const dy = Math.abs(py - ey);
      if (dy > bestDist) continue;
      const xIdx = Math.floor((px - ox) / cellSize);
      if (xIdx >= 0 && xIdx < w) {
        bestDist = dy;
        bestEdge = { dir: 'v', x: xIdx, y };
      }
    }

    return { edge: bestEdge, cell };
  }

  _updateHover(px, py) {
    const hit = this._hitTest(px, py);
    this.hoverEdge = this.mode === 'wall' ? hit.edge : null;
    this.hoverCell = this.mode !== 'wall' ? hit.cell : null;
  }

  _handleCanvasClick(px, py) {
    const hit = this._hitTest(px, py);
    if (this.mode === 'wall') {
      if (!hit.edge) return;
      const set = hit.edge.dir === 'h' ? this.hPassages : this.vPassages;
      const k = `${hit.edge.x},${hit.edge.y}`;
      if (set.has(k)) set.delete(k);
      else set.add(k);
      this.audio?.playUiClick?.();
      this._recomputeConnectivity();
      this.render();
      return;
    }

    if (!hit.cell) return;
    const { x, y } = hit.cell;
    if (this.mode === 'spawn') {
      const idx = this.spawns.findIndex((s) => s[0] === x && s[1] === y);
      if (idx >= 0) {
        this.spawns.splice(idx, 1);
      } else {
        if (this.spawns.length >= 16) {
          this.onToast?.('最多设置 16 个出生点', 'warn', 1600);
          return;
        }
        this.spawns.push([x, y]);
      }
      this.audio?.playUiClick?.();
      this._recomputeConnectivity();
      this.render();
    } else if (this.mode === 'no_crate') {
      const k = `${x},${y}`;
      if (this.noCrateCells.has(k)) this.noCrateCells.delete(k);
      else this.noCrateCells.add(k);
      this.audio?.playUiClick?.();
      this._recomputeConnectivity();
      this.render();
    }
  }

  toMapObject() {
    const passages = [];
    for (let y = 0; y < this.height; y++) {
      for (let x = 0; x < this.width - 1; x++) {
        if (this.hPassages.has(`${x},${y}`)) {
          passages.push([x, y, x + 1, y]);
        }
      }
    }
    for (let y = 0; y < this.height - 1; y++) {
      for (let x = 0; x < this.width; x++) {
        if (this.vPassages.has(`${x},${y}`)) {
          passages.push([x, y, x, y + 1]);
        }
      }
    }

    const noCrate = [];
    for (const k of this.noCrateCells) {
      const [xStr, yStr] = k.split(',');
      const x = Number(xStr);
      const y = Number(yStr);
      if (x >= 0 && x < this.width && y >= 0 && y < this.height) {
        noCrate.push([x, y]);
      }
    }
    noCrate.sort((a, b) => a[1] - b[1] || a[0] - b[0]);

    const cleanSpawns = this.spawns
      .filter(([x, y]) => x >= 0 && x < this.width && y >= 0 && y < this.height)
      .map(([x, y]) => [x, y]);

    const name = (this._dom?.nameInput?.value || this.mapName || '自定义竞技场').trim();
    const id = slugifyId(name);

    return {
      id,
      name,
      author: 'Web Map Editor',
      version: '1.0.0',
      description: `${this.width}×${this.height} 自定义迷宫地图`,
      width: this.width,
      height: this.height,
      passages,
      spawns: cleanSpawns,
      no_crate_cells: noCrate,
    };
  }

  exportJson() {
    const obj = this.toMapObject();
    const text = JSON.stringify(obj, null, 2) + '\n';
    const blob = new Blob([text], { type: 'application/json;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = 'map.json';
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    this.onToast?.(`已导出 map.json（放入 mods/maps/${obj.id}/ 即可扫描加载）`, 'ok', 2800);
  }

  render() {
    const d = this._dom;
    if (!d || !d.canvas || !this.isOpen) return;

    const canvas = d.canvas;
    const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
    const cssW = Math.max(280, Math.round(canvas.clientWidth || 620));
    const cssH = Math.max(220, Math.round(canvas.clientHeight || 340));
    const bw = Math.round(cssW * dpr);
    const bh = Math.round(cssH * dpr);
    if (canvas.width !== bw || canvas.height !== bh) {
      canvas.width = bw;
      canvas.height = bh;
    }

    const ctx = canvas.getContext('2d');
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    // Clean light arcade backdrop
    ctx.fillStyle = '#FFFFFF';
    ctx.fillRect(0, 0, cssW, cssH);

    const pad = 18;
    const cellSize = Math.floor(Math.min((cssW - pad * 2) / this.width, (cssH - pad * 2) / this.height));
    const gridW = cellSize * this.width;
    const gridH = cellSize * this.height;
    const ox = Math.round((cssW - gridW) * 0.5);
    const oy = Math.round((cssH - gridH) * 0.5);
    this.layout = { ox, oy, cellSize };

    const wallThick = Math.max(4, Math.round(cellSize * 0.14));
    const borderExtra = wallThick * 0.5 + 1.5;

    // Outer 4399 black border + #E6E6E6 floor
    ctx.fillStyle = '#000000';
    ctx.fillRect(ox - borderExtra, oy - borderExtra, gridW + borderExtra * 2, gridH + borderExtra * 2);
    ctx.fillStyle = '#E6E6E6';
    ctx.fillRect(ox, oy, gridW, gridH);

    // Draw cells: unreachable red tint, no-crate hatching, subtle grid lines
    for (let y = 0; y < this.height; y++) {
      for (let x = 0; x < this.width; x++) {
        const cx = ox + x * cellSize;
        const cy = oy + y * cellSize;
        const key = `${x},${y}`;

        if (!this.reachable.has(key)) {
          ctx.fillStyle = 'rgba(230, 25, 25, 0.20)';
          ctx.fillRect(cx, cy, cellSize, cellSize);
        }

        if (this.noCrateCells.has(key)) {
          ctx.fillStyle = 'rgba(230, 106, 0, 0.16)';
          ctx.fillRect(cx + 2, cy + 2, cellSize - 4, cellSize - 4);
          ctx.strokeStyle = 'rgba(200, 88, 0, 0.52)';
          ctx.lineWidth = 1.2;
          ctx.beginPath();
          ctx.moveTo(cx + 5, cy + 5);
          ctx.lineTo(cx + cellSize - 5, cy + cellSize - 5);
          ctx.moveTo(cx + cellSize - 5, cy + 5);
          ctx.lineTo(cx + 5, cy + cellSize - 5);
          ctx.stroke();
        }

        if (this.hoverCell && this.hoverCell.x === x && this.hoverCell.y === y) {
          ctx.fillStyle = this.mode === 'spawn' ? 'rgba(26, 83, 255, 0.18)' : 'rgba(230, 106, 0, 0.22)';
          ctx.fillRect(cx + 1, cy + 1, cellSize - 2, cellSize - 2);
        }
      }
    }

    // Subtle interior guide grid
    ctx.strokeStyle = 'rgba(0, 0, 0, 0.09)';
    ctx.lineWidth = 1;
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    for (let x = 1; x < this.width; x++) {
      ctx.moveTo(ox + x * cellSize, oy);
      ctx.lineTo(ox + x * cellSize, oy + gridH);
    }
    for (let y = 1; y < this.height; y++) {
      ctx.moveTo(ox, oy + y * cellSize);
      ctx.lineTo(ox + gridW, oy + y * cellSize);
    }
    ctx.stroke();
    ctx.setLineDash([]);

    // Draw outer perimeter walls + solid interior walls (#4D4D4D)
    ctx.strokeStyle = '#4D4D4D';
    ctx.lineWidth = wallThick;
    ctx.lineCap = 'square';
    ctx.beginPath();
    // Perimeter
    ctx.moveTo(ox, oy);
    ctx.lineTo(ox + gridW, oy);
    ctx.lineTo(ox + gridW, oy + gridH);
    ctx.lineTo(ox, oy + gridH);
    ctx.closePath();

    // Closed interior vertical walls (where hPassages does NOT contain x,y)
    for (let y = 0; y < this.height; y++) {
      for (let x = 0; x < this.width - 1; x++) {
        if (!this.hPassages.has(`${x},${y}`)) {
          const ex = ox + (x + 1) * cellSize;
          ctx.moveTo(ex, oy + y * cellSize);
          ctx.lineTo(ex, oy + (y + 1) * cellSize);
        }
      }
    }
    // Closed interior horizontal walls (where vPassages does NOT contain x,y)
    for (let y = 0; y < this.height - 1; y++) {
      for (let x = 0; x < this.width; x++) {
        if (!this.vPassages.has(`${x},${y}`)) {
          const ey = oy + (y + 1) * cellSize;
          ctx.moveTo(ox + x * cellSize, ey);
          ctx.lineTo(ox + (x + 1) * cellSize, ey);
        }
      }
    }
    ctx.stroke();

    // Hover edge highlight in Wall mode
    if (this.mode === 'wall' && this.hoverEdge) {
      const { dir, x, y } = this.hoverEdge;
      const isOpen = dir === 'h' ? this.hPassages.has(`${x},${y}`) : this.vPassages.has(`${x},${y}`);
      ctx.strokeStyle = isOpen ? 'rgba(230, 25, 25, 0.78)' : 'rgba(25, 168, 25, 0.85)';
      ctx.lineWidth = wallThick + 2;
      ctx.lineCap = 'round';
      ctx.beginPath();
      if (dir === 'h') {
        const ex = ox + (x + 1) * cellSize;
        ctx.moveTo(ex, oy + y * cellSize + 3);
        ctx.lineTo(ex, oy + (y + 1) * cellSize - 3);
      } else {
        const ey = oy + (y + 1) * cellSize;
        ctx.moveTo(ox + x * cellSize + 3, ey);
        ctx.lineTo(ox + (x + 1) * cellSize - 3, ey);
      }
      ctx.stroke();
    }

    // Draw spawn markers (numbered badges)
    const spawnR = Math.max(8, Math.min(14, cellSize * 0.28));
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.font = `900 ${Math.max(9, Math.round(spawnR * 1.1))}px "Microsoft YaHei", system-ui, sans-serif`;
    for (let i = 0; i < this.spawns.length; i++) {
      const [sx, sy] = this.spawns[i];
      if (sx < 0 || sx >= this.width || sy < 0 || sy >= this.height) continue;
      const cx = ox + (sx + 0.5) * cellSize;
      const cy = oy + (sy + 0.5) * cellSize;
      ctx.beginPath();
      ctx.arc(cx, cy, spawnR, 0, Math.PI * 2);
      ctx.fillStyle = i === 0 ? '#E61919' : i === 1 ? '#19A819' : '#1A53FF';
      ctx.fill();
      ctx.strokeStyle = '#FFFFFF';
      ctx.lineWidth = 2;
      ctx.stroke();
      ctx.fillStyle = '#FFFFFF';
      ctx.fillText(String(i + 1), cx, cy + 0.5);
    }
  }
}

if (typeof window !== 'undefined') {
  window.MapEditor = MapEditor;
}
