# 当前交接

## 主仓：桌面双端迁移

产品与验证的上一份完整交接：`git show 6cad6338b4f55411bfb559668406ee8664899a54:agents/CURRENT.md`。从 [GPUI 对照](../docs/GPUI-PARITY.md)核对未迁移的交互和验收矩阵。旧壳仍是默认入口及回退。

已交付的原生范围涉及实例库、安装与下载中心、服主接入/建服、远程面板、实例设置、桌面启动脚本、诊断重试、服主 JVM 参数和本机首页图片；不同提交的真窗、回环、无头、真 JVM 与对应工件须分别看完整交接。未完成项仍含旧图迁入、图库后续操作、背景音乐、服主原文着色与 Java 选择对照、双端状态和权限组合、窄窗、真实账号和实际进世界。未以自动化推断主观手感。服主堆参数的签名真窗及 4097 MiB 保存证据见[服主 JVM](../docs/GPUI-SERVER-JVM.md)。

首页取景产品 `9c45c7bfbd8167c1a1a5045fdc660b7738aaff1a`，`dev/main` / `main`。支持独立入库、拖动／细调、铺满／保留整图、同一裁切下对照无效果、显式应用和取消，本机图片限额、方向和副本独立管理。证据位于仓外 `lab/diagnostics/runs/gpui-native-pilot/home-scene-parity/`：旧版选择合成图后拖动并取消，首页不变、图库保留副本；原生候选真窗通过预备图库实操，拖动至 74/24、模糊 5、对照不改参数、应用并进首页，之后切换保留整张再取消，磁盘仍为已应用的铺满构图（`foreground-before.json`、`foreground-applied.json`）。交付 Release 真窗重开已显示保存的画面（`release-delivery.log`、`delivery-window.sha256`）。原生系统选择器出现，但桌面工具未完成文件名操作；直接选图、取消不留副本和只入库仍由 `headless-delivery.log` 的 2 项覆盖。详见[首页画面](../docs/GPUI-HOME-SCENE.md)。原有 36 项未提交保留，未推送、未发布。

## 仓库智能体上下文

分支 `codex/agent-context-audit` 在关联工作树完成受控消融和规则迁移，主仓的已有在途改动未归入本次。实际分支、HEAD、未提交状态以 `node scripts/brief.mjs` 为准。评分和验证边界见[审计结果](../docs/research/AGENT-CONTEXT-AUDIT.md)，旧指令和反例按[历史索引](../docs/archive/README.md#2026-12-07-智能体上下文基线)查找。
