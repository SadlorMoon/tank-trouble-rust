import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmdirSync,
  unlinkSync, writeFileSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const output = join(root, "local_assets/sounds/4399_original");
const ffmpeg = process.env.TANK_FFMPEG || (process.platform === "win32" ? "ffmpeg.exe" : "ffmpeg");
const sampleRate = 44_100;
const rates = [5_512.5, 11_025, 22_050, 44_100];
const silentIds = new Set([5, 6, 19, 24, 30, null]);
const names = [
  // SWF character ID, linkage name, standard basename, attached AS variable
  [2, "soundMineLand", "mine_land", "soundMineLand"],
  [3, "soundHomingFire", "homing_fire", "soundHoming3"],
  [4, "soundHoming2", "homing_ping", "soundHoming2"],
  [5, "pingpong", "bounce_0", "soundBounce0"],
  [6, "pingpong2", "bounce_1", "soundBounce1"],
  [7, "soundPoof", "poof", "soundPoof"],
  [8, "soundLaser", "laser", "soundLaser"],
  [9, "soundFragBomb", "burst", "soundExplosion3"],
  [10, "soundMineActivate", "mine_activate", "soundMineActivate"],
  [11, "soundFragmentHit", "fragment_hit_0", "soundFragmentHit"],
  [12, "soundFragmentHit2", "fragment_hit_1", "soundFragmentHit2"],
  [13, "soundCrateLand", "crate_land", "soundCrateLand"],
  [14, "explosion5", "explosion", "soundExplosion"],
  [15, "soundRemoteSignal", "remote_signal", "soundRemoteSignal"],
  [16, "soundBullet", "bullet", "soundBullet"],
  [17, "soundFragment", "frag_fire", "soundFragment"],
  [18, "soundMineDetonateCharge", "mine_countdown", "soundMineDetonate"],
  [19, "click", "click", null],
  [20, "explosion3", "explosion_layer", "soundExplosion2"],
  [21, "soundMineArm", "mine_arm", "soundMineArm"],
  [22, "explosion4", "explosion_alt", null],
  [23, "soundHoming", "homing_lock", "soundHoming"],
  [24, "crateSpawn", "crate_spawn", "soundCrate"],
  [25, "soundDeathRayCharge", "death_ray_charge", "soundDeathRayCharge"],
  [26, "soundDeathRayFire", "death_ray_fire", "soundDeathRayFire"],
  [27, "soundGatlingMotor", "gatling_motor", "soundGatlingMotor"],
  [28, "soundGatlingMotorStart", "gatling_start", "soundGatlingMotorStart"],
  [29, "soundGatlingMotorStop", "gatling_stop", "soundGatlingMotorStop"],
  [30, "soundGatlingShot", "gatling_shot", "soundGatlingShot"],
  [31, "load", "ui_click", "soundClick"],
];

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const isPcmSilent = (wav) => wav.subarray(44).every((byte) => byte === 0);

function sourceDirectory() {
  if (process.env.TANK_4399_SOURCE) return resolve(process.env.TANK_4399_SOURCE);
  for (const relative of ["../桂/tank", "../../../桂/tank"]) {
    const candidate = resolve(root, relative);
    if (existsSync(join(candidate, "xml/TankTroublev40.xml"))) return candidate;
  }
  throw new Error("找不到 4399 提取目录，请设置 TANK_4399_SOURCE");
}

function verifyAdpcm(flv, data) {
  if (flv.toString("ascii", 0, 3) !== "FLV") return false;
  const packets = [];
  for (let offset = flv.readUInt32BE(5) + 4; offset + 15 <= flv.length;) {
    const size = flv.readUIntBE(offset + 1, 3);
    const end = offset + 11 + size;
    if (end + 4 > flv.length) return false;
    if (flv[offset] === 8 && size > 0) {
      if (flv[offset + 11] >> 4 !== 1) return false;
      packets.push(flv.subarray(offset + 12, end));
    }
    offset = end + 4;
  }
  return Buffer.concat(packets).equals(data);
}

function exportEntry(source, directory, entry, hashes, bindings) {
  const [id, linkage, basename, variable] = entry;
  const info = hashes.get(id);
  if (!info || info.linkage !== linkage) throw new Error(`Unexpected SWF binding for ID ${id}`);
  if (variable && bindings.get(variable) !== linkage) {
    throw new Error(`Unexpected attachSound binding for ${variable}`);
  }
  const isMp3 = info.format === 2;
  const filename = `${id}_${linkage}.${isMp3 ? "mp3" : "flv"}`;
  const input = join(source, "export_game/sounds", filename);
  const bytes = readFileSync(input);
  const payloadMatches = isMp3
    ? bytes.equals(info.data.subarray(2))
    : info.format === 1 && verifyAdpcm(bytes, info.data);
  if (!payloadMatches) throw new Error(`Source payload differs from SWF XML: ${filename}`);

  const seek = isMp3 ? info.data.readInt16LE(0) : 0;
  const sourceRate = rates[info.rate];
  if (seek < 0 || !sourceRate) throw new Error(`Unsupported SWF sample range: ${filename}`);
  // FLV reports the truncated 5512 Hz rate. The SWF rate is exactly 44100 / 8.
  const resample = sourceRate === 5_512.5
    ? "asetrate=11025,aresample=88200,asetrate=44100"
    : "aresample=44100";
  const file = `${basename}.wav`;
  const path = join(directory, file);
  runFfmpeg(["-i", input, "-map", "0:a:0", "-af",
    `atrim=start_sample=${seek}:end_sample=${seek + info.samples},${resample}`, path]);
  const wav = readFileSync(path);
  const frames = info.samples * (sampleRate / sourceRate);
  verifyWav(wav, file, frames);
  const silent = isPcmSilent(wav);
  return { id, linkage, variable, source: filename, sourceSha256: sha256(bytes),
    sourceRate, sourceFrames: info.samples, mp3SeekSamples: seek, file, frames, silent,
    sha256: sha256(wav) };
}

function runFfmpeg(args) {
  const path = args.pop();
  const result = spawnSync(ffmpeg, [
    "-nostdin", "-hide_banner", "-loglevel", "error", "-xerror", ...args,
    "-map_metadata", "-1", "-c:a", "pcm_s16le", "-ac", "1", "-ar", String(sampleRate),
    "-fflags", "+bitexact", path,
  ], { stdio: ["ignore", "inherit", "inherit"], windowsHide: true });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`FFmpeg failed for ${path} (${result.status})`);
}

function verifyWav(bytes, filename, frames) {
  if (bytes.length !== 44 + 2 * frames ||
      bytes.toString("ascii", 0, 4) !== "RIFF" ||
      bytes.readUInt32LE(4) !== bytes.length - 8 ||
      bytes.toString("ascii", 8, 16) !== "WAVEfmt " ||
      bytes.readUInt32LE(16) !== 16 || bytes.readUInt16LE(20) !== 1 ||
      bytes.readUInt16LE(22) !== 1 || bytes.readUInt32LE(24) !== sampleRate ||
      bytes.readUInt32LE(28) !== sampleRate * 2 || bytes.readUInt16LE(32) !== 2 ||
      bytes.readUInt16LE(34) !== 16 || bytes.toString("ascii", 36, 40) !== "data" ||
      bytes.readUInt32LE(40) !== frames * 2) {
    throw new Error(`Unexpected PCM data or sample count: ${filename} (expected ${frames}, got ${(bytes.length - 44) / 2})`);
  }
}

export function parseManifest(contents) {
  const manifest = JSON.parse(contents);
  if (manifest?.version !== 1 || manifest.format !== "pcm_s16le" ||
      manifest.sampleRate !== sampleRate || manifest.channels !== 1 ||
      !Array.isArray(manifest.entries) || manifest.entries.length !== names.length + 1) {
    throw new Error("音效清单的版本、PCM 格式或条目数不符");
  }
  const expected = [...names, [null, null, "empty_stream", null]];
  const byFile = new Map();
  for (const entry of manifest.entries) {
    if (typeof entry?.file !== "string" || byFile.has(entry.file)) {
      throw new Error("音效清单包含无效或重复文件名");
    }
    byFile.set(entry.file, entry);
  }
  return expected.map(([id, linkage, basename, variable]) => {
    const file = `${basename}.wav`;
    const entry = byFile.get(file);
    const validHash = (value) => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
    if (!entry || entry.id !== id || entry.linkage !== linkage || entry.variable !== variable ||
        !validHash(entry.sha256) || !validHash(entry.sourceSha256) ||
        !Number.isSafeInteger(entry.frames) || entry.frames < 1 || entry.silent !== silentIds.has(id)) {
      throw new Error(`音效清单映射或元数据错误：${file}`);
    }
    if (id === null) {
      if (entry.source !== "-1.wav" || entry.sourceRate !== null || entry.sourceFrames !== 0 ||
          entry.placeholder !== true || entry.frames !== 1 || "mp3SeekSamples" in entry) {
        throw new Error("空流占位元数据错误");
      }
    } else {
      const codec = [4, 7, 11, 12, 13, 31].includes(id) ? "flv" : "mp3";
      if (entry.source !== `${id}_${linkage}.${codec}` || "placeholder" in entry ||
          !rates.includes(entry.sourceRate) || !Number.isSafeInteger(entry.sourceFrames) ||
          entry.sourceFrames < 1 || entry.frames !== entry.sourceFrames * (sampleRate / entry.sourceRate) ||
          !Number.isInteger(entry.mp3SeekSamples) || entry.mp3SeekSamples < 0 ||
          entry.mp3SeekSamples > 32_767 || (codec === "flv" && entry.mp3SeekSamples !== 0)) {
        throw new Error(`SWF 来源或帧数错误：${file}`);
      }
    }
    return entry;
  });
}

export function verifyPack(directory) {
  const entries = parseManifest(readFileSync(join(directory, "manifest.json"), "utf8"));
  const wavNames = readdirSync(directory).filter((name) => /\.wav$/i.test(name));
  if (wavNames.length !== entries.length) throw new Error("音效目录中的 WAV 文件数有误");
  for (const entry of entries) {
    const wav = readFileSync(join(directory, entry.file));
    verifyWav(wav, entry.file, entry.frames);
    if (sha256(wav) !== entry.sha256 || isPcmSilent(wav) !== entry.silent) {
      throw new Error(`WAV 的 SHA-256 或静音标记不符：${entry.file}`);
    }
  }
  return entries;
}

function publish(directory, file) {
  const from = join(directory, file);
  const to = join(output, file);
  try {
    if (readFileSync(from).equals(readFileSync(to))) return;
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
  }
  renameSync(from, to);
}

function exportPack() {
  const source = sourceDirectory();
  const xml = readFileSync(join(source, "xml/TankTroublev40.xml"), "utf8");
  const frame = readFileSync(join(source, "export_game/scripts/frame_1/DoAction.as"), "utf8");
  const bindings = new Map([...frame.matchAll(/\b(\w+)\.attachSound\("([^"]+)"\)/g)]
    .map(([, variable, linkage]) => [variable, linkage]));
  if (bindings.size !== names.filter(([, , , variable]) => variable).length) {
    throw new Error("主时间轴的 attachSound 数量与映射不符");
  }
  for (const sprite of ["179_sliderEnabler", "201_sliderChoice"]) {
    const slider = readFileSync(join(source, `export_game/scripts/DefineSprite_${sprite}/frame_1/DoAction.as`), "utf8");
    if (!/\bsound\.attachSound\("click"\)/.test(slider)) throw new Error(`滑块声音绑定错误：${sprite}`);
  }
  const sounds = new Map();
  const pattern = /<item type="DefineSoundTag"[^>]*\bsoundData="([0-9a-f]+)" soundFormat="(\d+)" soundId="(\d+)" soundRate="(\d+)" soundSampleCount="(\d+)"[^>]*\/>\s*<item type="ExportAssetsTag"[^>]*>\s*<tags>\s*<item>\3<\/item>\s*<\/tags>\s*<names>\s*<item>([^<]+)<\/item>/gi;
  for (const [, hex, format, id, rate, samples, linkage] of xml.matchAll(pattern)) {
    sounds.set(Number(id), {
      data: Buffer.from(hex, "hex"), format: Number(format), rate: Number(rate),
      samples: Number(samples), linkage,
    });
  }
  if (sounds.size !== names.length || xml.match(/type="DefineSoundTag"/g)?.length !== names.length) {
    throw new Error("Expected exactly 30 linked DefineSound tags");
  }
  const heads = [...xml.matchAll(/type="SoundStreamHead2?Tag"[^>]*streamSoundSampleCount="(\d+)"/g)];
  const emptyStream = readFileSync(join(source, "export_game/sounds/-1.wav"));
  if (heads.length === 0 || heads.some((head) => head[1] !== "0") ||
      /type="(?:SoundStreamBlock|StartSound2?|DefineButtonSound)Tag"/.test(xml) || emptyStream.length !== 44 ||
      emptyStream.toString("ascii", 36, 40) !== "data" || emptyStream.readUInt32LE(40) !== 0) {
    throw new Error("Expected -1.wav to be an empty SWF stream export");
  }

  mkdirSync(output, { recursive: true });
  const staging = mkdtempSync(join(output, ".export-"));
  try {
    const entries = names.map((entry) => exportEntry(source, staging, entry, sounds, bindings));
    const file = "empty_stream.wav";
    const path = join(staging, file);
    runFfmpeg(["-f", "lavfi", "-i", "anullsrc=r=44100:cl=mono",
      "-af", "atrim=end_sample=1", path]);
    const wav = readFileSync(path);
    verifyWav(wav, file, 1);
    if (wav.readInt16LE(44) !== 0) throw new Error("Expected one silent sample");
    entries.push({ id: null, linkage: null, variable: null, source: "-1.wav",
      sourceSha256: sha256(emptyStream), sourceRate: null, sourceFrames: 0,
      placeholder: true, file, frames: 1, silent: true, sha256: sha256(wav) });
    const manifest = { version: 1, format: "pcm_s16le", sampleRate, channels: 1, entries };
    writeFileSync(join(staging, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
    verifyPack(staging);
    for (const entry of entries) publish(staging, entry.file);
    publish(staging, "manifest.json");
    console.log(`已从 SWF 导出并校验 30 条音轨与 1 个空流占位：${output}`);
  } finally {
    for (const file of readdirSync(staging)) unlinkSync(join(staging, file));
    rmdirSync(staging);
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, directory, ...rest] = process.argv.slice(2);
  if (command === undefined) {
    exportPack();
  } else if (command === "--check" && rest.length === 0) {
    const target = directory ? resolve(directory) : output;
    verifyPack(target);
    console.log(`已校验 31 条清单映射、PCM 与 SHA-256：${target}`);
  } else {
    throw new Error("用法：node tools/export_sound_pack.mjs [--check [音效包目录]]");
  }
}
