import assert from "node:assert/strict";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmdirSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { parseManifest, verifyPack } from "../../../tools/export_sound_pack.mjs";

const directory = fileURLToPath(new URL("../../../local_assets/sounds/4399_original/", import.meta.url));
const manifestPath = join(directory, "manifest.json");
const exported = existsSync(directory);

test("拒绝无效 JSON、错误的 PCM 格式与条目数", () => {
  assert.throws(() => parseManifest('{ "entries": [ }'), SyntaxError);
  assert.throws(() => parseManifest("null"), /PCM/);
  const metadata = { version: 1, format: "pcm_s16le", sampleRate: 44_100, channels: 1, entries: [] };
  assert.throws(() => parseManifest(JSON.stringify(metadata)), /条目数/);
  metadata.entries = Array.from({ length: 31 }, (_, index) => ({ file: `${index}.wav` }));
  metadata.channels = 2;
  assert.throws(() => parseManifest(JSON.stringify(metadata)), /PCM/);
  metadata.channels = 1;
  metadata.entries[1].file = metadata.entries[0].file;
  assert.throws(() => parseManifest(JSON.stringify(metadata)), /重复文件名/);
});

test("校验全部 31 条映射、WAV 与摘要", { skip: !exported }, () => {
  const entries = verifyPack(directory);
  assert.deepEqual(entries.slice(0, -1).map(({ id }) => id), Array.from({ length: 30 }, (_, i) => i + 2));
  assert.deepEqual(entries.filter(({ silent }) => silent).map(({ id }) => id), [5, 6, 19, 24, 30, null]);
  assert.equal(entries.at(-1).frames, 1);
});

test("拒绝映射、原采样元数据和空流占位被篡改的清单", { skip: !exported }, () => {
  const contents = readFileSync(manifestPath, "utf8");
  const base = JSON.parse(contents);
  for (const [file, mutation, message] of [
    ["bounce_0.wav", { file: "../bounce_0.wav" }, /映射/],
    ["bullet.wav", { variable: "soundPoof" }, /映射/],
    ["crate_spawn.wav", { silent: false }, /元数据/],
    ["mine_land.wav", { sha256: "invalid" }, /元数据/],
    ["laser.wav", { source: "8_other.flv" }, /来源/],
    ["homing_ping.wav", { sourceFrames: 10 }, /帧数/],
    ["empty_stream.wav", { placeholder: false }, /占位/],
  ]) {
    const manifest = structuredClone(base);
    const entry = manifest.entries.find((candidate) => candidate.file === file);
    Object.assign(entry, mutation);
    assert.throws(() => parseManifest(JSON.stringify(manifest)), message, file);
  }
  base.entries.reverse();
  assert.equal(parseManifest(JSON.stringify(base))[0].file, "mine_land.wav");
});

test("拒绝 WAV 标头、PCM 和目录文件数发生变化", { skip: !exported }, () => {
  const entries = parseManifest(readFileSync(manifestPath, "utf8"));
  const temp = mkdtempSync(join(tmpdir(), "tank-sound-manifest-"));
  const copied = [];
  try {
    for (const name of ["manifest.json", ...entries.map(({ file }) => file)]) {
      const dest = join(temp, name);
      copyFileSync(join(directory, name), dest);
      copied.push(dest);
    }
    const bullet = join(temp, "bullet.wav");
    const original = readFileSync(bullet);
    const damaged = Buffer.from(original);
    damaged.writeUInt16LE(4, 32);
    writeFileSync(bullet, damaged);
    assert.throws(() => verifyPack(temp), /PCM/);
    original.copy(damaged);
    damaged[50] ^= 1;
    writeFileSync(bullet, damaged);
    assert.throws(() => verifyPack(temp), /SHA-256/);
    writeFileSync(bullet, original);
    const extra = join(temp, "extra.wav");
    writeFileSync(extra, original);
    copied.push(extra);
    assert.throws(() => verifyPack(temp), /WAV 文件数/);
  } finally {
    for (const file of copied) unlinkSync(file);
    rmdirSync(temp);
  }
});
