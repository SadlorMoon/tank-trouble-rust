#!/usr/bin/env node
// Browser smoke check for the pure-Rust web client, run in a headless Chromium.
//
// What it does (each step saves a screenshot in --out and fails on any console
// error, page error or missing reaction):
//   1. desktop 1920x1080: main menu, then Enter starts a 1v1 against Laika;
//   2. clicks the left side card, answers the file picker with a generated PNG,
//      and checks the picture is kept in the browser and on the local server;
//   3. reloads and checks the picture comes back;
//   4. phone 844x390 (touch): main menu, a match, and a tap on the side card
//      must open the picture picker (not the floating joystick).
//
// It is a smoke check, not a feel or frame-rate test: real devices still decide those.
//
// Needs Node 18+ and the `playwright` package with its Chromium (the Claude Code
// cloud containers have both). Usage, from the repository root:
//   cargo build -p tank_server            # or --release
//   node tools/browser_smoke.cjs --out /tmp/smoke
//   node tools/browser_smoke.cjs --url http://127.0.0.1:18080/ --out /tmp/smoke   # running server
// The server it starts serves a temporary copy of web/, so replays and pictures
// it saves never land in the repository.
'use strict';

const fs = require('fs');
const os = require('os');
const path = require('path');
const net = require('net');
const zlib = require('zlib');
const { spawn } = require('child_process');

const REPO = path.resolve(__dirname, '..');
const PORTRAIT_KEY_PREFIX = 'tank_portrait_v1_';

function parseArgs(argv) {
  const opts = { out: null, url: null, server: null, keep: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const next = () => {
      if (i + 1 >= argv.length) throw new Error(`${a} needs a value`);
      return argv[++i];
    };
    if (a === '--out') opts.out = path.resolve(next());
    else if (a === '--url') opts.url = next();
    else if (a === '--server') opts.server = path.resolve(next());
    else if (a === '--keep-temp') opts.keep = true;
    else if (a === '-h' || a === '--help') {
      console.log(fs.readFileSync(__filename, 'utf8').split('\n').slice(1, 22).map((l) => l.replace(/^\/\/ ?/, '')).join('\n'));
      process.exit(0);
    } else throw new Error(`unknown argument ${a}`);
  }
  if (!opts.out) opts.out = fs.mkdtempSync(path.join(os.tmpdir(), 'tank_browser_smoke_'));
  return opts;
}

function findServer(explicit) {
  if (explicit) return explicit;
  const target = process.env.CARGO_TARGET_DIR ? path.resolve(process.env.CARGO_TARGET_DIR) : path.join(REPO, 'target');
  const exe = process.platform === 'win32' ? 'tank_server.exe' : 'tank_server';
  for (const profile of ['release', 'debug']) {
    const p = path.join(target, profile, exe);
    if (fs.existsSync(p)) return p;
  }
  throw new Error('tank_server not built: run `cargo build -p tank_server` (or pass --server / --url)');
}

function freePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.once('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const { port } = srv.address();
      srv.close(() => resolve(port));
    });
  });
}

// A temporary root holding a copy of web/ and links to the read-only asset folders,
// so the server's data folders (replays/, logs/) are made there.
function makeTempRoot() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'tank_browser_root_'));
  fs.cpSync(path.join(REPO, 'web'), path.join(root, 'web'), { recursive: true });
  for (const dir of ['local_assets', 'mods']) {
    const src = path.join(REPO, dir);
    if (!fs.existsSync(src)) continue;
    try {
      fs.symlinkSync(src, path.join(root, dir), 'dir');
    } catch {
      // Windows without symlink rights: skins and mods are optional for this check.
    }
  }
  return root;
}

async function startServer(opts) {
  const exe = findServer(opts.server);
  const port = await freePort();
  const root = makeTempRoot();
  const child = spawn(exe, ['--bind', `127.0.0.1:${port}`, '--web-dir', path.join(root, 'web')], {
    cwd: root,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let log = '';
  child.stdout.on('data', (d) => (log += d));
  child.stderr.on('data', (d) => (log += d));
  const url = `http://127.0.0.1:${port}/`;
  const deadline = Date.now() + 20000;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) throw new Error(`tank_server exited early:\n${log}`);
    try {
      const res = await fetch(url + 'api/health');
      if (res.ok) return { url, child, root };
    } catch {
      // not listening yet
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  child.kill();
  throw new Error(`tank_server did not answer on ${url}:\n${log}`);
}

// --- a tiny RGBA PNG encoder, so the check needs no picture files ----------------
const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
function crc32(buf) {
  let c = 0xffffffff;
  for (const b of buf) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}
function testPicturePng(w, h) {
  const raw = Buffer.alloc((w * 4 + 1) * h);
  for (let y = 0; y < h; y++) {
    const row = y * (w * 4 + 1);
    raw[row] = 0; // no filter
    for (let x = 0; x < w; x++) {
      const i = row + 1 + x * 4;
      const ring = (x - w / 2) ** 2 + (y - h / 3) ** 2 < (w / 4) ** 2;
      raw[i] = ring ? 250 : 40 + Math.floor((200 * y) / h);
      raw[i + 1] = ring ? 200 : 80 + Math.floor((150 * x) / w);
      raw[i + 2] = ring ? 60 : 210;
      raw[i + 3] = 255;
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

// --- checks --------------------------------------------------------------------------
const failures = [];
const notes = [];
function fail(step, msg) {
  failures.push(`${step}: ${msg}`);
  console.log(`  FAIL ${msg}`);
}
function ok(msg) {
  notes.push(msg);
  console.log(`  ok   ${msg}`);
}

function watchConsole(page, step) {
  page.on('console', (m) => {
    if (m.type() === 'error') fail(step, `console error: ${m.text()}`);
  });
  page.on('pageerror', (e) => fail(step, `page error: ${e.message}`));
}

async function shot(page, out, name) {
  const file = path.join(out, `${name}.png`);
  await page.screenshot({ path: file });
  console.log(`  shot ${file}`);
}

async function openGame(page, url) {
  await page.goto(url, { waitUntil: 'load' });
  await page.waitForSelector('canvas', { timeout: 15000 });
  await page.waitForTimeout(2500);
}

// Points down the left edge where the left side card of a 1v1 sits: the card is
// centred at 1080p and moves up on a phone when the touch controls show.
function leftCardSpots(viewport) {
  const x = Math.round(viewport.width * 0.05);
  return [0.535, 0.3, 0.45, 0.62].map((f) => ({ x, y: Math.round(viewport.height * f) }));
}

// Presses each spot until one opens the picture picker, then answers it with `png`.
async function pickPortraitBy(page, step, press, spots, png) {
  for (const spot of spots) {
    const chooser = page.waitForEvent('filechooser', { timeout: 1500 }).catch(() => null);
    await press(spot);
    const fc = await chooser;
    if (!fc) continue;
    ok(`the side card at (${spot.x}, ${spot.y}) opened the picture picker`);
    // Hand over the bytes, not a path: the page reads the file after this returns.
    if (png) await fc.setFiles({ name: 'portrait.png', mimeType: 'image/png', buffer: png });
    return true;
  }
  fail(step, 'pressing the left side card did not open the picture picker');
  return false;
}

async function stored(page, seat) {
  return page.evaluate((key) => window.localStorage.getItem(key), PORTRAIT_KEY_PREFIX + seat);
}

async function desktop(browser, url, out) {
  const step = 'desktop';
  console.log('[desktop 1920x1080]');
  const viewport = { width: 1920, height: 1080 };
  const ctx = await browser.newContext({ viewport, deviceScaleFactor: 1 });
  const page = await ctx.newPage();
  watchConsole(page, step);
  await openGame(page, url);
  await shot(page, out, 'desktop-1-menu');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(2500);
  await shot(page, out, 'desktop-2-match');

  const picked = await pickPortraitBy(page, step, (p) => page.mouse.click(p.x, p.y), leftCardSpots(viewport), testPicturePng(300, 400));
  if (picked) {
    let saved = null;
    for (let i = 0; i < 30 && !saved; i++) {
      await page.waitForTimeout(200);
      saved = await stored(page, 0);
    }
    if (saved) ok(`the picture was kept in the browser (${saved.length} base64 chars)`);
    else fail(step, 'the picked picture was not kept in browser storage');
    await page.waitForTimeout(500);
    await shot(page, out, 'desktop-3-portrait');
    const api = await page.evaluate(async (u) => (await fetch(u + 'api/portraits')).text(), url);
    if (api.includes('"0":')) ok('the local server kept seat 0\'s picture');
    else fail(step, `the local server did not keep the picture: ${api.slice(0, 120)}`);

    await openGame(page, url);
    if (await stored(page, 0)) ok('the picture is still there after a reload');
    else fail(step, 'the picture was lost on reload');
    await page.keyboard.press('Enter');
    await page.waitForTimeout(2000);
    await shot(page, out, 'desktop-4-after-reload');
  }
  await ctx.close();
}

async function phone(browser, url, out) {
  const step = 'phone';
  console.log('[phone 844x390, touch]');
  const viewport = { width: 844, height: 390 };
  const ctx = await browser.newContext({ viewport, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  const page = await ctx.newPage();
  watchConsole(page, step);
  await openGame(page, url);
  await shot(page, out, 'phone-1-menu');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(2000);
  // Touch once in the open maze so the touch controls show, as on a real phone.
  await page.touchscreen.tap(Math.round(viewport.width * 0.5), Math.round(viewport.height * 0.5));
  await page.waitForTimeout(500);
  await shot(page, out, 'phone-2-match');
  await pickPortraitBy(page, step, (p) => page.touchscreen.tap(p.x, p.y), leftCardSpots(viewport), null);
  await ctx.close();
}

(async () => {
  const opts = parseArgs(process.argv.slice(2));
  fs.mkdirSync(opts.out, { recursive: true });
  let chromium;
  try {
    ({ chromium } = require('playwright'));
  } catch {
    console.error('playwright is not installed here: this check runs where Node can load it (the Claude Code cloud has it)');
    process.exit(2);
  }
  let server = null;
  let url = opts.url;
  if (!url) {
    server = await startServer(opts);
    url = server.url;
  }
  if (!url.endsWith('/')) url += '/';
  console.log(`browser smoke against ${url}, screenshots in ${opts.out}`);
  const browser = await chromium.launch();
  try {
    await desktop(browser, url, opts.out);
    await phone(browser, url, opts.out);
  } catch (e) {
    failures.push(`crashed: ${e.stack || e}`);
  } finally {
    await browser.close();
    if (server) {
      server.child.kill();
      if (!opts.keep) fs.rmSync(server.root, { recursive: true, force: true });
    }
  }
  if (failures.length) {
    console.log(`\nBROWSER SMOKE FAILED (${failures.length}):\n- ${failures.join('\n- ')}`);
    process.exit(1);
  }
  console.log(`\nBROWSER SMOKE OK (${notes.length} checks). Look at the screenshots too: layout and pictures need eyes.`);
})();
