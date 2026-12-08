# 坦克动荡 Pure 4399 — 社区 Mod 扩展目录 (`mods/`)

像 Minecraft 一样即拖即用！将自定义 **皮肤、音效、地图、特效、AI Bot** 放入对应子目录即可**热加载生效**，**无需重启 `tank_server`**。

## 目录结构一览

```text
mods/
├── README.md                  # 本指南
├── _templates/                # 社区模板（以 _ 开头，服务端自动跳过，供复制改写）
│   ├── skin_template/         # 皮肤部分覆写模板 (pack.json + manifest.json)
│   ├── sound_template/        # 音效部分覆写模板 (pack.json + manifest.json)
│   └── bot_template/          # 25 行最小可运行 Python Bot 模板 (bot.json + bot.py)
├── skins/<你的模组ID>/        # 自定义贴图皮肤包 (pack.json + manifest.json + PNG/WebP)
├── sounds/<你的模组ID>/       # 自定义音效包 (pack.json + manifest.json + WAV/OGG/MP3)
├── maps/<你的模组ID>/         # 自定义竞技场地图 (map.json)
│   └── crossroads/map.json    # 内置示例：7×5 十字路口对称竞技场
├── vfx/<你的模组ID>/          # 声明式粒子/激光/护盾特效预设 (vfx.json)
│   └── neon_arcade/vfx.json   # 内置示例：赛博霓虹街机配色特效包
└── bots/<你的模组ID>/         # 自定义 AI Bot (bot.json + 脚本/程序，仅主机可见)
```

## 命名与热加载规则

- **模组 ID (`<id>`)**：文件夹名只能包含 ASCII 字母、数字、下划线或连字符（`[a-zA-Z0-9_-]+`，长度 1–64）。
- **临时禁用模组**：在文件夹名前加下划线（如 `_my_skin`）或点号（`.my_skin`），服务端会自动忽略它；`_templates/` 也是因此被自动跳过。
- **零重启热加载**：每次请求 `GET /api/mods` 或 `GET /api/bots` 都会实时扫描 `mods/`，放好文件后刷新网页即可看到新模组。
- **隐私与安全**：
  - `skins/`、`sounds/`、`maps/`、`vfx/` 通过 `/mods/<类型>/<id>/<相对路径>` 提供给前端加载。
  - `bots/` **绝不会通过 HTTP 暴露**（请求 `/mods/bots/...` 一律返回 `403 Forbidden`），保护房主本地 Bot 源码隐私。

---

## 1. 制作自定义皮肤 (`mods/skins/<id>/`)

复制 `mods/_templates/skin_template/` 到 `mods/skins/<你的ID>/`：

- `pack.json`：填写 `id`、`name`、`author`、`version`、`description`、`fallback: "4399_original"`。
- `manifest.json`：只需列出你替换的贴图（如 `tank/hull_base.png`、`crates/crate.png`），**未列出的所有贴图都会自动回退到原版 `4399_original`**！
- 支持格式：`PNG`、`WebP`。

## 2. 制作自定义音效 (`mods/sounds/<id>/`)

复制 `mods/_templates/sound_template/` 到 `mods/sounds/<你的ID>/`：

- `pack.json`：填写元数据与 `"fallback": "4399_original"`。
- `manifest.json`：在 `entries` 中列出你替换的音频文件（如 `bullet.wav`、`explosion.wav`），其余音效自动回退到原版 30 条 4399 音效。
- 支持格式：`WAV`、`OGG`、`MP3`。

## 3. 制作自定义地图 (`mods/maps/<id>/map.json`)

参考内置示例 `mods/maps/crossroads/map.json`：

```json
{
  "id": "crossroads",
  "name": "十字路口竞技场",
  "author": "Pure 4399 Community",
  "version": "1.0.0",
  "description": "7×5 四向对称竞技场",
  "width": 7,
  "height": 5,
  "passages": [[0, 0, 1, 0], [0, 0, 0, 1]],
  "spawns": [[0, 0], [6, 4]],
  "no_crate_cells": [[0, 0], [6, 4]]
}
```

- `width`、`height`：网格尺寸，范围 `2..=32`（左上角为 `[0, 0]`）。
- `passages`：每条 `[x1, y1, x2, y2]` 打通一对**上下或左右相邻**的格子（未打通的边就是迷宫墙体）。
- `spawns`（可选）：推荐出生格坐标列表 `[x, y]`。
- `no_crate_cells`（可选）：禁止空投武器箱的格子列表 `[x, y]`。
- 校验接口：`GET /api/mods/maps/<id>`。

## 4. 制作自定义特效预设 (`mods/vfx/<id>/vfx.json`)

参考内置示例 `mods/vfx/neon_arcade/vfx.json`，无需写一行代码，用声明式 JSON 即可改写爆炸、激光、护盾、火花与死光的配色和缩放倍率：

```json
{
  "id": "neon_arcade",
  "name": "霓虹街机 (Neon Arcade)",
  "author": "Pure 4399 Community",
  "version": "1.0.0",
  "description": "赛博霓虹配色特效包",
  "overrides": {
    "particle_scale": 1.25,
    "explosion": { "primary_color": "#FF2E97", "secondary_color": "#00F5FF", "scale": 1.3 },
    "laser": { "beam_color": "#00F5FF", "core_color": "#FFFFFF", "glow_color": "#FF2E97" },
    "shield": { "ring_color": "#00E5FF", "wave_color": "#B347FF" },
    "sparks": { "wall_chip_color": "#FFE600", "ember_color": "#FF2E97", "scale": 1.35 }
  }
}
```

## 5. 制作自定义 AI Bot (`mods/bots/<id>/`)

复制 `mods/_templates/bot_template/` 到 `mods/bots/<你的ID>/`：

- `bot.json`：声明 `command`（例如 `["python", "bot.py"]`），其中的相对脚本路径会自动解析为当前 Bot 文件夹内的绝对路径。
- `bot.py`：遵循标准 4399 Bot SDK v1（`stdin` 逐行读取观测 JSON，`stdout` 输出 `{"forward","backward","left","right","fire","thought"}` 并 `flush=True`；详见 `docs/BOT_SDK_4399_指南.md`）。
- 放置后自动出现在 `/api/bots` 与 `/api/mods` 列表中，联机房主可直接将其加入房间对战！
