# ds-executor 近期表达

历史原文已[归档](../../docs/archive/journals/2026-11-05-main-ds-executor-NOTES.md)。当前任务先看 [ROADMAP](../../docs/ROADMAP.md#9-当前调度与交付接点) 与本地CURRENT；归档结论绑定当时SHA。新表达从此向下追加，不回填过去状态。


## W-157 · 2026-11-08 21:21 · 整合包兼容首批公开样本盘点与回传

- 表达类型：修改、验证。
- 主题与状态：modpack-compat-samples-round-1；needs_review。
- 内容：本地 FO 5.4.1 mrpack（58,960 bytes，sha256 256b1ae9…）为 index+overrides；GTNH Mobile 2.9.0 mrpack 738,543,409 bytes，index 仅声明 minecraft 1.7.10、mods 全在 overrides；CurseForge ATM9 0.3.2 ZIP 94,182,396 bytes，manifest 声明 1.20.1+forge-47.3.7；GTNH Prism 2.9.0 ZIP 747,848,389 bytes，含 instance.cfg/mmc-pack.json/patches，mmc-pack 为 1.7.10+Forge 10.13.4.1614+LWJGL3 3.4.3；HMCL 自有格式为 modpack.json+minecraft/pack.json，PCL CE 默认导出 Modrinth 格式，两者无固定公开样本；packwiz 示例为 1.19+Quilt 0.17.0；ATLauncher All The Forge 10 v11.3.0 为 1.21.1+NeoForge 21.1.264，实例识别 instance.json；Technic GTNH 2.8.4 为 1.7.10+Solder，匿名 API 401；FTB Evolution 1.47.0 为 1.21.1+NeoForge 21.1.265，实例识别 instance.json+version.json。
- 工程影响：为整合包兼容首批适配提供公开、可复现的输入集合与已知限制；不影响当前 main 产品行为。
- 依据：fixtures/m4/fabulously-optimized-5.4.1.mrpack（sha256 256b1ae9…）；远端 HEAD/Range 核对 GTNH mrpack、ATM9 ZIP、GTNH Prism ZIP；公开 API 核对 FTB 125/100598、ATLauncher AllTheForge10/v11.3.0；HMCL/PCL CE/packwiz/Technic 文档与源码；共享队列消息 7c44f2bc。
- 工作范围：fixtures/。
- 后续计划：leader 确认是否将清单落盘为持久证据或排期适配；如需真实导入回归，在测试副本按清单 URL 执行。
- 未决或分歧：未完整下载大包、未执行安装/启动；LittleSkin 不在本卡枚举范围，未取样本；等待 leader 审阅清单与后续排期。
