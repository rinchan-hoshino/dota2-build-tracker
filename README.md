# Fulcrum

免填 Steam ID、零登录、纯原生 Windows 单文件 Dota 2 双模战术 HUD（纯 Rust + Direct2D / DirectWrite / DirectComposition / WIC），同时支持 **Mode 1 排位 BP 选人助手** 与 **Mode 2 暗黑狂欢 Act II（狂欢中路）局内动态向导**。

## 核心特性

- **双模自动路由 + 手动切换（`BP | 狂欢`）**：
  - **Mode 1（排位全选 AP / 队长模式 CM）**：内置 127 英雄离线 16:9 肖像图集（`assets/hero_portraits.bin`），三维对数胜率推荐引擎、5v5 选人肖像条、7v7 暗灰斜斩禁选列、自动 Pick / 智能 Ban 切换与顶栏被动识图。
  - **Mode 2（暗黑狂欢 Act II / 狂欢中路 v2.0）**：读取 Valve 官方本地 GSI `map.customgamename` 自动切入，废除常驻 3-Tab，按游戏阶段在 `开局选人` / `三选一决策` / `4 列商店实时决策` / `战斗折叠胶囊` 间自动切换；内置完整六神装全盘托管底盘（鞋类 / 过渡 / 双核心 / 古董 / 难五保命大件 + 不占格魔晶/银月）与全图标小件配方弹层。
- **4 列全要素商店与三选一点击穿透原位标注**：
  - 独立 DirectComposition 透明点击穿透层（`WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` + `WDA_EXCLUDEFROMCAPTURE`），永不抢夺 Dota 2 焦点、100% 鼠标点击穿透、战斗期立刻隐藏 0 遮挡。
  - 覆盖 4 列商店全部消费项（列 1–3 成品与变高散件的绿词条/红邪异/`-20%`折扣/已拥有态/锁列图钉、列 4 `强化`/`限时特惠`/`生命 +1`、底中免费/付费刷新），原位绘制 `特惠必拿`、`买强化`、`买 1..3`、`钉住列`、`免费刷新`、`避坑`、`?` 角标，严格遵守当前金币预算；三选一纪念品/强化纳入底部红条诅咒罚分并自动标出唯一 `主推` 青铜切角框。
- **Dota 2 锻铁青铜视觉统一**：玄铁深底（`#0B0D10`）、磨砂石板与风化青铜金线（`#B89758`）切角框；Mode 1 支持 `460×600` / `324×40` 双形态，Mode 2 采用 `360×620` 贴边侧栏 + `324×40` 战斗折叠胶囊 + 渐进式披露浮层（流派切换 / 槽位配方 / 工具抽屉）。
- **100% 合规零封号只读边界**：绝不读取游戏进程内存、绝不注入 DLL、绝不模拟键鼠输入；仅使用 Valve 官方本地 HTTP GSI（`127.0.0.1:43895/gsi`）、系统只读 GDI 截屏、本地离线图标匹配与 Windows 原生离线 `Windows.Media.Ocr`。
- **静默安全的原地自动更新**：启动后后台静默检查更新，无更新时顶栏零占位；发现新版时仅在顶栏右侧点亮克制的青铜微标（`↑ vX.Y.Z`），也可在 Mode 2 工具箱或系统托盘右键随时手动检查；点击后在本地校验数字签名与完整性并无黑框原子替换重启，100% 保留本地配置与 GSI 设置。

## 快捷操作

- `Alt+B`：全局唤起 / 显隐悬浮窗（或展开/收起面板）
- `Alt+R`：在暗黑狂欢模式下立即触发单次商店/三选一重扫并刷新原位角标
- 顶栏 `BP | 狂欢`：随时手动切换排位 BP 与暗黑狂欢向导视图
- 排位模式点击 5v5 / 7v7 槽位：弹出内联搜索覆写浮层（支持中文、英文、拼音首字母）；右键清空槽位
- 拖拽顶栏移动窗口；点击 `顶` 切换置顶锁定；点击 `▾` / `▴` 折叠或展开迷你胶囊；右键系统托盘可刷新数据或退出

## 纯 Rust 工具链与构建（零 Python 依赖）

所有资产烘焙、数据更新与绿色便携包打包均收拢在纯 Rust `xtask` 子命令中：

```bash
# 1. 更新 Mode 1 OpenDota 高分局对阵矩阵与 16:9 英雄肖像图集
cargo run -p xtask -- fetch-meta
cargo run -p xtask -- build-portraits

# 2. 更新 Mode 2 暗黑狂欢离线目录与图标图集（内置 copy_lint 门禁）
cargo run -p xtask -- fetch-rpg-data
cargo run -p xtask -- build-rpg-icons

# 3. 编译 Windows Release、打包便携包并发布至个人 COS 自动更新源
cargo xwin build --release --target x86_64-pc-windows-msvc
cargo run -p xtask -- package
cargo run -p xtask -- publish-cos --notes "更新说明"
```

## 许可与分发

Fulcrum 基于 MIT 协议开源（见随包附带的 `LICENSE` 与 `THIRD_PARTY_NOTICES.md`），便携包（`Fulcrum-vX.Y.Z-win64-portable.zip`）与原地自动更新通道通过个人分发源提供。
