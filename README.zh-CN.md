# Dota 2 Build Tracker (DBT)

[English](README.md) | 简体中文

免费、开源的 Windows 原生 Dota 2 游戏内悬浮窗助手，同时支持 **排位 BP（AP / CM）** 与 **迷乱奇境（Midway of Madness）**。

- **零登录、免填 Steam ID**：解压即用，不收集任何账号或对局隐私。
- **纯只读边界**：仅通过 Valve 官方本地 GSI（Game State Integration）与被动窗口画面捕获工作，不读游戏内存，不注入 DLL，不模拟任何键鼠操作。
- **完全开源可审计**：全部源码基于 MIT 协议公开，更新包通过 GitHub Releases 分发并采用 Ed25519 数字签名校验。
- **10 种 Dota 2 官方语言**：首次启动自动识别系统语言（未命中回落英文），随时在右上角 `[⚙]` 设置菜单切换 `跟随系统`、`English`、`Deutsch`、`Español`、`Français`、`Português (Brasil)`、`Русский`、`简体中文`、`繁體中文`、`日本語`、`한국어`。

## 功能一览

### 模式一：排位 BP（全阵营选择 AP / 队长模式 CM）
- **实时选人与智能禁选**：融合高分局英雄克制矩阵（经验贝叶斯平滑）、队友协同与 6 维阵容结构（先手、前排、推进、团战、输出/肉山、对线），实时计算天辉与夜魇胜率天平。
- **自动同步**：
  - 自动发现 Steam 目录并写入 Valve 官方本地 GSI 配置（`127.0.0.1:43895/gsi`），自动识别选人阶段、己方阵营与队长模式 24 步选禁进程。
  - 选人阶段自动对顶栏 10 选人槽与 10 禁选条进行本地离线肖像匹配。
- **随时手动覆写**：点击任意选人或禁选槽位即可搜索覆写（支持中文、英文与拼音首字母），右键清空槽位。

### 模式二：迷乱奇境（Midway of Madness）
- **反事实缺件掉分 6 件套优先级**：覆盖全部 31 位迷乱英雄，每个流派提供过滤陷阱出装的完整 6 件套（附替补装、内联递归合成树、反事实 `T0..T3` 与 `缺-XX%` 强度落差，以及高掉分古董核心的二阶合成底材前置）。
- **5 维平等跨局收藏**：装备、强化（按技能 `skill:<id>` 或具体词条 `affix_id`）、加点顺序、流派 `*` / 全局 `#` 纪念品（含防盲选熔断双标）与英雄/默认流派均可独立收藏并跨局保存，旧版配置自动无损迁移至 `%LOCALAPPDATA%\DBT`。
- **第一关拉比克触发阿哈利姆独立打法（31 英雄全覆盖）**：仅在第一关遇到拉比克（或背包持有阿哈利姆之书）后才会在流派栏出现可选的「阿哈利姆」胶囊，附带独立 6 件套、加点顺序、访客与特惠建议以及独立星标桶。全程绝不自动强切，由你手动点击决定是否走阿哈利姆路线。
- **双窗协同**：
  - **右侧策略面板（GPUI 锻铜剧场）**：紧凑 `28px` 流派胶囊、单行三合一 `[强化 · 加点 · 纪念品]` 微条与按需抽屉、`56px` 完整 6 件套卡片（`28×28` 图标 + 本地化装备名 + `T0..T3`/`缺-XX%`）与可折叠「其他」装备池。
  - **游戏内透明直贴叠加层（DirectComposition）**：打开商店时直接在游戏画面上标注优先购买成品、预算内散件、核心古董二阶底材（`◆底材`）、合成条目、右栏强化/纪念品/买命选项（含收藏星标与高优数据对比双标）与建议解锁提示。弹出 3×3 强化镶嵌窗口时直接指出最适配槽位，持有未分配技能点时在底部技能栏高亮加点提示。
- **局前辅助**：选人界面直接在 31 英雄网格上标注推荐英雄（自动跳过带锁与已被队友选走的英雄，收藏英雄同档优先），8×8 升级树界面按序号标出推荐点亮顺序。
- **全本地离线识别**：内置 `rten` + `PP-OCRv6` 本地识别引擎，不上传任何游戏截图。

### 窗口交互
- **不抢游戏焦点**：默认采用无焦点悬浮窗，点击面板不打断 Dota 2 操作（仅在点击搜索框输入文字时获取键盘焦点）。
- **鼠标穿透与自动收起**：支持一键开关鼠标穿透、三档透明度调节，以及战斗中自动收起为右上角精简条（附带当前流派打法提示），回到安全屋后自动展开。
- **手动确认更新**：启动后仅静默检查 GitHub Releases 是否有新版。发现新版时在顶栏显示 `↑ vX.Y.Z`，点击后打开「关于 DBT」查看更新日志，由你手动点击 `[立即更新]` 后才会下载并校验签名。

## 快速开始

1. 前往 [GitHub Releases](https://github.com/rinchan-hoshino/dota2-build-tracker/releases) 下载 `DBT-v0.5.2-win64-portable.zip`。
2. 解压到任意目录，双击运行 `dbt.exe`。
3. 在 Steam 中右键 Dota 2 → 属性 → 启动选项，填入 `-gamestateintegration`（也可直接点击面板提示条一键复制）。
4. 随时按 `Alt+B` 隐藏或唤起悬浮窗。

## 从源码构建

```bash
# 运行核心库单元测试
cargo test --lib

# 刷新 OpenDota 高分局对阵矩阵与 Valve 16:9 英雄肖像图集
cargo run -p xtask -- fetch-meta
cargo run -p xtask -- build-portraits

# Windows 原生 Release 构建（自动调用 Windows SDK fxc.exe 编译 GPUI D3D11 着色器）
cargo build --release --target x86_64-pc-windows-msvc

# macOS/Linux 交叉检查（如需本地 Release 交叉编译，传入 Windows 构建产出的 .cso 目录）
cargo xwin check --target x86_64-pc-windows-msvc
GPUI_SHADERS_DIR=/path/to/gpui_d3d11_cso cargo xwin build --release --target x86_64-pc-windows-msvc

# 打包便携版 ZIP（需要 ./models 或 DBT_MODELS_DIR 中的 4 个 PP-OCRv6 模型文件）
cargo run -p xtask -- package
```

## 开源许可与致谢

本项目基于 [MIT 协议](LICENSE) 开源。所使用的数据与开源组件致谢详见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
