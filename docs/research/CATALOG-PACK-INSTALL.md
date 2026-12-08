# 在线目录整合包：下载、安装与启动

下载中心对可解析的客户端发行版显示 **下载安装**。选定发行版后，直接创建一条持久的 `CatalogPack` 下载任务；不让用户先保存 ZIP 或 JSON 再导入，也不让来源页面冒充安装。用户现有账号选择仍然有效；不会自动伪造登录状态。

## 安装交付

| 来源 | 实际交付链 | 不支持的情况 |
| --- | --- | --- |
| [GTNH 官网](https://www.gtnewhorizons.com/downloads/) | 选定 Java 变体 → 官网 Prism/MultiMC ZIP → 原有 Prism ZIP 导入 → 安装运行库和资产 | 只接明确的官方客户端 ZIP；本地指纹不是官方签名。服务端、移动端不当客户端装 |
| [FTB](https://www.feed-the-beast.com/blog/p/ftb-api) | 精确的项目与发行版 ID → 验证官方版本清单 → 原有 FTB 清单导入与安装 | 缺失文件、未知或受限的客户端 URL 就报告，不静默跳过依赖 |
| [Technic](https://docs.solder.io/api/read/builds/) | 平台公布的官方 Solder 项目 → 指定 build → 原有 MD5 校验组件 ZIP → 原有导入与安装 | 自托管 Solder、任意外链 ZIP 不冒充官方可装，不执行自带安装器脚本 |
| [ATLauncher](https://wiki.atlauncher.com/api-docs/v2/query-examples/public/) | 公开版本 → 官方 CDN 上的 Configs.json → 原有清单和校验后的 Configs.zip → 安装 | 非标准启动器配置、仅浏览器下载的必需文件以及无法可靠解析的发行版不冒充可装 |
| Hangar / SpigotMC | 不在客户端整合包安装入口显示 | 插件需要明确服务器身份和受控维护生效；此次不使用保存 JAR 或更改正在运行的服务器假装完成 |
| MC 百科 | 原有详情链接 | 不是制品发行源 |

## 路径与启动意图

- [CatalogPackRelease](../../crates/ylmcl-contract/src/tasks.rs) 只持久化来源与固定发行版标识；[目录安装前置](../../crates/ylmcl-app/src/catalog_install.rs)重新解析官方制品，暂存到私有目录，继承已有的文件路径验证、原子发布、取消和库。进入实例安装后，任务把同一个实例绑定到重试，不再创建另一份实例。
- URL 白名单与清单声明的摘要各有职责。不信任项目标题、可随意变化的站外直链或未校验的目录数据。已有内容寻址缓存可复用符合校验的文件；GTNH 没有来源摘要，保存后仅按本地内容登记。
- 安装完成后通知；启动游戏仍必须由用户另外点选相应操作。
- 前置解析、续页与索引仍不在 UI 里实现。未加入 Rank Fusion、跨源聚合、自动实体匹配或第二套安装器。

## 验收说明

使用隔离资料验证来源，不执行安装器中任意第三方脚本、不改实际服务器。实际下载的 GTNH 2.9.2 Java 17–26 官方 ZIP 为 753,694,402 字节，包含 19,409 个条目，实际现代 Java 补丁声明 17/21/25/26。该真实 ZIP 通过现有导入和安装任务，隔离实例安装成功；单独的官网从零下载任务在短时负载探针中开始传输，但不把这两条证据伪称为一次在线完整任务或实际进入世界。

`catalog_install::tests::live_catalog_download_and_install` 可指定 `YLMCL_CATALOG_LIVE_PACK=ftb|gtnh|atl|technic`；默认不联网运行这项用例。可用 `YLMCL_CATALOG_LIVE_SECONDS` 调整试验期限；它不是产品超时。选定测试资料下 `YLMCL_CATALOG_OFFICIAL_TEST=1` 只改隔离资料的文件下载线路。GPUI 的 [目录 UI 回放](../../scripts/gpui/provider-catalog-replay.mjs)确认 GTNH 版本与下载安装按钮，不提交真实任务。

旧版 Forge 成为 FTB Infinity Lite 1.10 的实装阻点：所选版取到了约 150 MB 客户端材料，Forge 1.10.2 安装器却没有独立的 version.json。改为从同一个已验证的官方安装 JAR 读取 versionInfo 与内嵌 universal JAR，对齐目标 Minecraft、Forge 坐标及依赖文件后写入既有 CAS，不运行老安装器。对照 [PortableMC 旧版 Forge 分支](https://github.com/theorzr/portablemc/blob/main/portablemc/src/forge/mod.rs)，并用真实 12.18.3.2511 安装器验证此分支。该检查仍不等于重跑 FTB 发行版直至启动。

ATLauncher 样本的官方 CDN 曾因小文件传输超时进入冷却。对该格式的包导入单独限制并发与每源并发、给单文件更长的空闲阈值，不改用户的全局下载偏好。

后一轮还验证了旧版 Forge 的 Scala XML：原官方 JAR 存在，但独立 SHA-1 URL 是 404。下载描述现在直接采用已校验安装器旧式清单声明的 JAR SHA-1，不改坐标或降低校验；官方 JAR 实测摘要吻合，1.10.2/12.18.3.2511 的官方安装计划已通过。FTB 完整包没有在最后一次修正后重新跑完。

Technic Tekkit 2 两次走到官方 Solder 组件的真实传输，其中一次取完整合包组件、进入基础版本准备，之后到达试验时限。ATLauncher SkyFactory One 在收紧 CDN 并发后通过模组下载和配置 ZIP 解压、进入基础版本准备，仍未在试验窗口得到安装终态；详情入口已按实际公开 GraphQL 的 PackInput 参数校正。真实 GTNH ZIP 完成隔离安装；这些检查均未声称启动游戏或进入世界。
