# Stage 6 · 6Z17  整合包依赖补齐

## 为什么 ATM9 会停在 Structory

样本为 All the Mods 9 1.1.1，游戏版本 1.20.1。整合包 ZIP 共 51,433,990 字节，SHA-1 为 bcf232e85b4d200b3e65bc02facd98a179b685dd。核对 ZIP 清单和 CurseForge 官方批量接口时，435 项均为必需文件。7 项的项目许可字段为 false、文件仍可用、无下载地址。另 1 项的项目许可字段为 true，但文件标为不可用。旧版在构造下载计划时遇到第一个无法解析的文件就返回错误，因此没有进入逐个复用本机材料的步骤。

[CurseForge 分发开关说明](https://support.curseforge.com/support/solutions/articles/9000207877-project-distribution-toggle)解释了第三方下载与网页下载的区别。[PCL 的整合包安装流程](https://github.com/Meloong-Git/PCL/blob/805cbc97a5a9ea0965ead89f94155e5d3b69acf8/Plain%20Craft%20Launcher%202/Modules/Minecraft/ModModpack.vb#L265-L302)使用[资源版本解析器](https://github.com/Meloong-Git/PCL/blob/805cbc97a5a9ea0965ead89f94155e5d3b69acf8/Plain%20Craft%20Launcher%202/Modules/Resource/ResourceVersion.vb#L128-L139)。公开源码在地址为空时组合候选 CDN 地址并加入镜像。这个差异可以解释为什么 PCL 可能继续下载。没有复测玩家当时所用的 PCL 版本和线路。

## 真实样本核对

2026-12-20，Windows。通过以太网直连 CurseForge、Modrinth 和 Modrinth CDN，测试客户端显式关闭代理和重定向。使用启动器配置的 CurseForge 认证，仅向官方 API 查询项目和文件元数据。隔离副本仅包含实例登记与清单。以只读方式查找本机素材，写入独立验证目录。没有启动游戏或更改已有实例。

| 文件 | CurseForge 文件 ID | 隔离验证结果 |
| --- | --- | --- |
| Structory | [5351581](https://www.curseforge.com/minecraft/mc-mods/structory/files/5351581) | 本机查到相同文件 |
| Lionfish API | 5922047 | 文件被标为不可用，本机查到相同文件 |
| Dynamic Lights | 6044481 | 本机命中，另在 Modrinth 核对通过 |
| Entity Culling | 7078979 | Modrinth 精确匹配并下载验证 |
| Towers of the Wild Modded | [6353903](https://www.curseforge.com/minecraft/mc-mods/towers-of-the-wild-modded/files/6353903) | 仍需提供 |
| Options API | 6100812 | 本机命中，另在 Modrinth 核对通过 |
| More Overlays Updated | 6945288 | 本机查到相同文件 |
| Corail Tombstone | [6956885](https://www.curseforge.com/minecraft/mc-mods/corail-tombstone/files/6956885) | 仍需提供 |

8 个受阻文件中 6 个已实际写入隔离目录并复核。另对 Modrinth 返回的三份精确文件做了独立直连下载，SHA-1、SHA-512 与对应元数据相符。没有通过拼接未提供的地址获取文件。未下载其余 427 个普通依赖，未验证 ATM9 完整安装和进世界。目录、版本或平台分发状态变化可能改变结果。

## 交互和边界

- 玩家端在线安装与本地 CurseForge ZIP 导入共用清单处理。只接受有准确身份、大小、合法相对路径的文件，抢先体验、缺少有效摘要、无法确认项目或类型时安全停止。CLI 等没有补件界面的调用方保留明确失败。
- 普通依赖与受阻文件的自动核对并行。依次检查包内文件、CAS、已接入游戏与系统下载目录。限制在资源目录的顶层，先按长度筛选，最多收集 4096 个候选。只把公开清单中仍缺的 SHA-1 交给 Modrinth 官方接口，要求大小和摘要相同，下载限定官方 CDN。不会把本机文件名、路径和账号发给 Modrinth。
- 任务详情列出仍缺项，支持浏览器、选择文件和拖入。进入等待阶段后每三秒探测一次下载目录里的指定文件名。没有全盘后台监测。浏览器另存位置或自动改名时，可手动选择或拖入。所有写入均针对未发布的候选实例。校验通过才继续，不执行补件，不删除原件。任务中断后重新核对材料，手动取消走既有清理流程。
- 单独解压的验收包使用自己的 preview-data，若要复用已有实例，请在游戏库接入原有游戏目录。无需拷贝上个验收包的账号或下载记录。

## 验证

Rust 1.100.0，锁定依赖离线构建。应用及协议库 438 项、下载安装集成 125 项、GPUI 151 项，共 714 项通过。两工作区受影响目标 Clippy 通过。真实 JAR 对照与模拟界面回放分别统计。

使用 scripts/gpui/pack-files-replay.mjs 回放两个合成依赖，拒绝同大小的错误内容，接受更名后的正确文件，最后一项由下载目录自动识别。另测中断恢复后的 CAS 命中、过期尝试拒绝、主动取消保留原件、其他下载任务和服主套件拖放。原生验收包在隔离桌面打开 1280 × 820 客户区并正常退出。包内 12 个文件、程序配对和验收签名通过核验。未测试系统选择文件对话框及浏览器实际下载交互。
