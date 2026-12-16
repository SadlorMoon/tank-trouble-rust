# 备份文件夹（`backup/`）

2026-12-14 瘦身时，把新版不再用到的旧东西挪到这里。**游戏、服务器、测试和构建都不读这个文件夹**，删掉它也不影响任何功能；留着只是方便以后翻看。Git 历史里也都还有。

| 现在的位置 | 原来的位置 | 是什么 | 为什么不用了 |
| --- | --- | --- | --- |
| `launchers/` | `launchers/` | 5 个 Windows 双击启动脚本（`Start_4399_*.cmd`） | 桌面版直接双击 `target\release\tank_desktop.exe`（开局域网房间加 `--lan`）；联机服直接运行 `tank_server`（`--bind 0.0.0.0:8080 --web-dir web` 换端口）。其中网页启动脚本还在找早就不存在的 `web\tank_wasm.wasm`，每次都会误触发重编。 |
| `tools/dev_bench/bench.html` | `tools/dev_bench/` | T6.0 时期的离线压测页（手写 JS） | 压测已并进游戏本身：`/?bench=1`。这个旧页面需要的 JS 接口也已从 `tank_web` 去掉。 |
| `docs/OVERNIGHT_PURE_4399_REPORT.md` | `docs/` | 很早一版的通宵验收报告（8 个 crate、`tank_wasm.wasm`、253 项测试） | 内容全部过时，没有任何文件引用它；现状看 `docs/HANDOFF.md` 和 `docs/ROADMAP.md`。 |
| `mods/vfx/neon_arcade/vfx.json` | `mods/vfx/` | “特效包”示例 | 新版游戏从来不读特效包，服务器列出来也没人用；特效统一用原版 Flash 画法。 |
| `early_exploration_20261202/` | 本机早期 `Desktop\tank` | 2026-12-01~02 最早期探索成果（4399 SWF 魔改版、立项讨论记录、AS1 物理对照脚本） | 属于 Rust 正式复刻之前的早期探索，保留在 `backup/` 供回看与留档。 |

同一轮还从代码里删掉了（不是文件，所以没放进来，需要时看 Git 历史 `main` 上 2026-12-14 的瘦身提交）：

- 旧桌面端特效画法 `Desktop2af1767` 和 `/?vfx=1` 里的新旧对比（`compare=1`、`V`、`S` 键）。正式对局一直只用原版 Flash 画法，删之前和删之后 17 张自查截图逐字节相同。
- 服务器 `/api/mods` 里的 `vfx` 列表和 `/mods/vfx/...` 文件服务。

想恢复某个文件：`git mv backup/<路径> <原来的位置>`。
