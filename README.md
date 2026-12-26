# Fulcrum

免填 Steam ID、零登录、纯原生 Windows 单文件 Dota 2 排位 BP 实时战术 HUD（纯 Rust + Direct2D / DirectWrite / DirectComposition / WIC），专注提供高分局实时选人（Pick）与智能禁选（Ban）决策辅助。

## 核心特性

- **排位全选（AP）与队长模式（CM）双赛制实时辅助**：
  - 内置 127 英雄离线 16:9 肖像图集（`assets/hero_portraits.bin`）与 OpenDota 高分局对阵矩阵（`assets/meta_matrix.json`）。
  - 三维对数胜率推荐引擎（克制关系 + 队友协同 + 6 维阵容拼图），支持 5v5 选人肖像条、7v7 暗灰斜斩禁选列、自动 Pick / 智能 Ban 切换与天辉/夜魇实时胜率天平。
- **双通道只读自动同步**：
  - **Valve 官方本地 GSI**（`127.0.0.1:43895/gsi`）：自动发现 Steam 目录并安装 `gamestate_integration_fulcrum.cfg`，观战/队长模式全自动读取 24 步选禁与倒计时，自排模式自动感知选人阶段与己方阵营。
  - **顶栏被动识图**：选人阶段自动对 Dota 2 顶栏 10 选人槽位与 10 禁选条进行轻量 GDI 截屏与本地离线 NCC 匹配，无需配置、不读内存。
- **Dota 2 锻铁青铜视觉与无焦点抢占悬浮窗**：
  - 玄铁深底（`#0B0D10`）、磨砂石板与风化青铜金线（`#B89758`）切角框；支持 `460×600` 完整面板与 `324×40` 手动折叠胶囊（绝不擅自自动折叠）。
  - 默认 `WS_EX_NOACTIVATE` + `WM_MOUSEACTIVATE` 不抢占 Dota 2 焦点（仅在点击槽位打开搜索覆写框时获取键盘/中文输入法焦点）；支持 `Alt+T` 一键开关鼠标穿透、三档分层透明度（标准 / 轻透 / 半透）与穿透态按住 `Alt` 临时接管交互。
- **100% 合规零封号只读边界**：绝不读取游戏进程内存、绝不注入 DLL、绝不模拟键鼠输入、绝不挂全局键鼠钩子。
- **静默安全的原地自动更新**：启动后后台静默检查更新，无更新时顶栏零占位；发现新版时仅在顶栏右侧点亮克制的青铜微标（`↑ vX.Y.Z`），也可在系统托盘右键随时手动检查；点击后在本地校验数字签名与完整性并无黑框原子替换重启。

## 快捷操作

- `Alt+B`：全局唤起 / 显隐悬浮窗（若已折叠为状态条则自动展开）
- `Alt+T`：全局一键开关鼠标穿透（穿透开启时按住 `Alt` 可临时操作面板）
- 点击 5v5 / 7v7 槽位：弹出内联搜索覆写浮层（支持中文、英文、拼音首字母）；右键清空槽位
- 拖拽顶栏空白处移动窗口；点击 `AP/CM` 切换赛制；点击 `穿透` / `置顶` / `重置` / `▴` 控制窗口；右键系统托盘可切换显隐、穿透、透明度、刷新数据、检查更新或退出

## 纯 Rust 工具链与构建（零 Python 依赖）

所有资产烘焙、数据更新与绿色便携包打包均收拢在纯 Rust `xtask` 子命令中：

```bash
# 1. 更新 OpenDota 高分局对阵矩阵与 16:9 英雄肖像图集
cargo run -p xtask -- fetch-meta
cargo run -p xtask -- build-portraits

# 2. 编译静态 CRT Windows Release 并打包便携包
RUSTFLAGS="-C target-feature=+crt-static" cargo xwin build --release --target x86_64-pc-windows-msvc
cargo run -p xtask -- package
cargo run -p xtask -- publish-cos --notes "更新说明"
```

## 许可与分发

Fulcrum 基于 MIT 协议开源（见随包附带的 `LICENSE` 与 `THIRD_PARTY_NOTICES.md`），便携包（`Fulcrum-vX.Y.Z-win64-portable.zip`）与原地自动更新通道通过个人分发源提供。
