# Fulcrum

免填 Steam ID、零登录、纯原生 Windows 单文件 Dota 2 实时 BP 选人助手（Rust + Direct2D / DirectWrite）。

## 核心特性

- **开箱即用，零账号绑定**：内置 OpenDota 高分局（Divine + Immortal）全 127 英雄对阵矩阵，支持后台通过 WinHTTP 免 Key 增量刷新最新胜率到本地 `%LOCALAPPDATA%\Fulcrum\meta_matrix.json`。
- **三维统一对数胜率推荐引擎**：在 Log-odds 空间正交计算版本分路强度、经验贝叶斯收缩（$\kappa=150$）克制残差、阵容协同与六维短板凹饱和收益（先手硬控、前排承伤、推进折塔、团战爆发、物理持续/肉山、线优抗压），实时给出 Top 6 推荐、预期胜率净增幅、前三项理由徽标与敌方高危抢选/Ban 预警。
- **本地顺手池**：点击推荐列表左侧 `★` 即可将常用英雄收入本地顺手池，并支持一键仅看顺手池筛选。
- **100% 合规零封号双模感知**：
  - 自动读取 Steam 注册表与 `libraryfolders.vdf` 发现 Dota 2 目录，自动写入 `gamestate_integration_fulcrum.cfg`（绝不修改用户的 `localconfig.vdf`）；在选人阶段自动展开置顶，进入对局后自动折叠为迷你状态条。
  - 兼容 16:9（1080p / 2K / 4K）的纯被动顶栏 10 槽图像识别（仅 GDI 截屏 + 颜色梯度 NCC 匹配，不读内存、不注入 DLL）。
  - 0.5 秒键盘/鼠标秒改：点击任意 5v5 槽位或按 `Alt+B`，输入中文、英文、拼音首字母或黑话（如 `df`、`am`、`sf`、`卡尔`、`kael`）回车即填，不开游戏也能独立推演 BP。

## 快捷操作

- `Alt+B`：全局唤起/搜索聚焦/显隐悬浮窗
- 左键点击 5v5 槽位：激活该槽快速搜索；右键点击槽位：清空该槽
- 点击推荐英雄行：一键填入己方下一个空槽；点击行首 `★`：切换本地顺手池
- 拖拽顶栏移动窗口；点击 `顶` 切换置顶锁定；点击 `—` 折叠为迷你状态条；右键系统托盘可刷新数据或退出

## 数据更新

```bash
python3 tools/fetch_opendota_matrix.py
```

脚本遵守 OpenDota 免费接口 60 req/min 限速，自动拉取全英雄高分局胜率与对阵数据并生成紧凑的 `assets/meta_matrix.json`。
