# Fulcrum

免填 Steam ID、零登录、纯原生 Windows 单文件 Dota 2 实时 BP 战术 HUD（纯 Rust + Direct2D / DirectWrite / WIC）。

## 核心特性

- **Dota 2 锻铁青铜质感 + 头像优先 HUD**：玄铁深底（`#0B0D10`）、磨砂石板分层与风化青铜金线（`#B89758`）切角框；内置全 127 英雄离线 16:9 高清肖像图集（`assets/hero_portraits.bin`，约 `2.1 MB`，零联网秒开、内存占用 `< 15 MB`），5v5 选人肖像条（悬停显中文名）、7v7 降饱和暗灰斜斩禁选列、Top 5 大头像 + 金属分路角标 + 胜率差值条 + 极短战术短签，以及带 Top 2 迷你头像的折叠胶囊。
- **开箱即用，零账号绑定**：内置 OpenDota 高分局（Divine + Immortal）全英雄对阵矩阵，支持后台通过 WinHTTP 免 Key 增量刷新最新胜率到本地 `%LOCALAPPDATA%\Fulcrum\meta_matrix.json`。
- **三维统一对数胜率推荐引擎**：在 Log-odds 空间正交计算版本分路强度、经验贝叶斯收缩（$\kappa=150$）克制残差、阵容协同与六维短板凹饱和收益（先手硬控、前排承伤、推进折塔、团战爆发、物理持续/肉山、线优抗压），在队长模式禁用手自动切换为「推荐禁用 Top 5」。
- **100% 合规零封号双模感知**：
  - 自动读取 Steam 注册表与 `libraryfolders.vdf` 发现 Dota 2 目录，自动写入 `gamestate_integration_fulcrum.cfg`（绝不修改 `localconfig.vdf`）。
  - 兼容 16:9（1080p / 2K / 4K）的纯被动顶栏图像识别（仅 GDI 截屏 + NCC 匹配，不读内存、不注入 DLL）。
  - 点击任意 5v5 / 7v7 槽位即弹出轻量内联搜索浮层，支持中文、英文、拼音首字母与社区黑话（`df` / `am` / `sf` / `kael` 等）。

## 快捷操作

- `Alt+B`：全局唤起 / 显隐悬浮窗
- 左键点击 5v5 选人或 7v7 禁选槽位：打开内联覆写搜索浮层；右键点击槽位：清空该槽
- 点击推荐英雄行：一键填入下一个空槽；点击行首 `★`：切换本地顺手池
- 拖拽顶栏移动窗口；点击 `顶` 切换置顶锁定；点击 `—` 折叠为迷你胶囊；右键系统托盘可刷新数据或退出

## 纯 Rust 工具链与构建（零 Python 依赖）

所有资产烘焙、数据更新与绿色便携包打包均收拢在纯 Rust `xtask` 子命令中：

```bash
# 1. 更新 OpenDota 高分局对阵矩阵 (遵守 <=53 req/min 限速)
cargo run -p xtask -- fetch-meta

# 2. 拉取 Valve 官方 16:9 英雄肖像并烘焙离线紧凑图集 (assets/hero_portraits.bin)
cargo run -p xtask -- build-portraits

# 3. 从 1024px 透明 PNG 一键烘焙 256px icon.png 与多分辨率 fulcrum.ico (256/64/48/32/16px)
cargo run -p xtask -- build-icon --input path/to/icon_1024.png

# 4. 编译 Windows Release 并打包 GitHub Releases 绿色便携包
cargo xwin build --release --target x86_64-pc-windows-msvc
cargo run -p xtask -- package
```

## 分发方式

Fulcrum 为个人开源/独立工具，全部程序安装包（`Fulcrum-vX.Y.Z-win64-portable.zip`）与版本更新均通过个人 GitHub Releases 分发，运行期增量胜率直接走 OpenDota 公开只读接口。
