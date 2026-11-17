# 主控当前交接

更新于 2026-11-17。这里是主仓唯一在用的交接，其他 worktree 副本供溯源。`node scripts/brief.mjs` 显示实际主仓、当前树与 Git 状态。

## 当前任务

启动器全界面精修已实施并集成本地 `main`。产品提交为 `985ebd3d0a2be5121442b394e320508e5432784e`，在主仓当前工作树实施。覆盖首页、实例库和版本详情、原版与资源下载、任务历史、Java、运行与诊断、设置和账号。视觉沿用群系、方块地形与玩家模型，操作侧新增原生快速前往、常驻任务入口、任务返回时恢复浏览上下文、资源目标显式选择和分组设置草稿。[设计与验收](../docs/FRONTEND-DESIGN.md#2026-11-17-启动器界面精修)记录入口、约束和证据。

该提交通过前端测试 120 项、浏览器回归 8 条、独立 Tauri 测试 11 项、预览与原生构建。隔离 Windows 实测覆盖设置持久化、Java 清单、账号窗口、实例设置、诊断、浅色模式、退出及真实回环链接下载，35 B 进度与校验回执正常。工件 SHA-256 为 `e8c43483b6e665ce5872387c20681d1525bfaa4df8d084f6bb3a8a6d4c7723ca`。验收索引 `<workspace>-ui-polish-2026-11-17/native-window-acceptance.json`。在线账号授权、第三方资源真实安装和进入游戏世界仍在实机验收范围。

用户反馈原 EXE 双击打不开。[F28](FAILURES.md#f28--默认启动路径的配置错误导致静默退出)复现了本机默认开发配置缺少 `settings` 时的退出 101。当前产品修复 `66e4d925646f1ed3d5547fa128ba684f58cabd9b` 将配置和路径初始化移到 Tauri `setup` 前，坏配置通过启动错误窗口明确提示。本机单独备份 `%APPDATA%/YLMCL-rust/launcher.json.before-20261117-open.bak`，仅补齐当前格式的默认 `settings`，已有字段值保留。修复版内嵌工件 SHA-256 `dcc0a5824b67b4297364802d459e9d2595026677bc1a89a0ace6aed15faef33e`，位于 `%LOCALAPPDATA%/YLMCL/dev-builds/<SHA256>/ylmcl-desktop.exe`。已用 ShellExecute 无参数和默认数据及 WebView2 目录打开原工件及修复版，UI Automation 读到“开始游戏”，运行 RID 8192。独立 Tauri 11 项通过。验收 `<workspace>-ui-polish-2026-11-17/direct-open/acceptance.json`。

随后据截图完成 [F29](FAILURES.md#f29--无参数启动成功后本机实例记录与玩家外观仍不可用) 修复。产品提交 `03f77ec0f7c3b0aa740cfa2d9c9927c255c85744`。Rust 列表只返回可读实例的已保存选中项。首页有记录问题时显示诊断入口，运行与诊断展示实际文件路径和读取原因。对本机 18 份旧 `instance.json` 逐条校验并做一次性原子替换，原文备份在 `%APPDATA%/YLMCL-rust/record-backups/20261117-instance-settings`，保留原标识、选中项和游戏路径。恢复后 18 条记录可读、0 条读取错误、16 条已安装。另一个 26.3 实例待安装，已存在的本地 1.7.10 目录有 JAR、缺版本 JSON。

新工件 SHA-256 `3cd5ec57937db1b70842aeaf654e78df8dd89a4311d3d1f109d3a75cd2ee94af`，位于 `%LOCALAPPDATA%/YLMCL/dev-builds/<SHA256>/ylmcl-desktop.exe`。受影响的 App 与 Contract 428 项、Tauri 11 项、前端 120 项、浏览器 8 条通过。默认真实数据验证首页、实例库、玩家外观与皮肤入口、账号、Java、诊断、设置、任务页。旧记录副本验证错误详情和默认玩家外观。Windows 无参数打开后已呈现“启动游戏”和“打开实例库”。证据在 `<workspace>-ui-polish-2026-11-17/record-recovery/`。

Java 页截图后的修复见 [F30](FAILURES.md#f30--java-清单读取失败被显示为零个运行时)。产品提交 `b7639acabf0ca2ce6de288420d7e1adf9a5b4a00`。按现行格式一次性补齐本机 `java/inventory.json` 的 `schema_version` 和空扫描记录，逐字节备份在 `%APPDATA%/YLMCL-rust/java/inventory.json.before-20261117-java.bak`。Rust 错误携带清单路径。前端明确报告读不到清单，清单未确认时暂停实例 Java 状态请求。真实 Windows 窗口重新扫描找到 Microsoft OpenJDK 17.0.8+7-LTS、21.0.7+6-LTS、25.0.1+8-LTS，18 个实例选择器可用。隔离实例验证固定 Java 25 并恢复自动。无参数打开新工件并停在 Java 页，SHA-256 `1e78e50b496cc9fce071dcbe32abad57c1cdbb55d0c927e76033141e5fd6d99a`，`%LOCALAPPDATA%/YLMCL/dev-builds/<SHA256>/ylmcl-desktop.exe`。Java 相关 App 测试 25 项、Tauri 11 项、前端 120 项、浏览器 8 条通过。证据 `<workspace>-ui-polish-2026-11-17/java-recovery/`。

### 实例库恢复与逐项实机验收

产品提交 `055ddbea33f6b77595ce7214be1c7ebd39f4b686` 已在主仓 `main`。实例库默认显示「全部实例」，单个版本池仍可切换。首次和普通扫描查已知目录，固定卷搜索使用「深度扫描」。深扫跳过识别到的缓存、其他 YLMCL 受管实例及项目夹具。扫描完成或取消后刷新共享实例列表。修复了大 JAR 的总大小门槛、NeoForge 描述符优先级，以及启用与禁用的同名 Mod 并存时的提示。见 [F31](FAILURES.md#f31--默认版本池随启动选中项变动并隐藏可读实例) 和 [F32](FAILURES.md#f32--真实-neoforge-整合包的可读-mod-元数据被跳过或误报)。

本机数据恢复前有 95 条可读记录，其中 77 条为扫描写入的未编辑测试索引，来自 26 个验收、基准和仓库样本目录。按确切清单移至 `%APPDATA%/YLMCL-rust/record-backups/20261117-scan-recovery`，操作范围仅为启动器索引。核对保存原 18 份记录及原启动器配置的哈希。恢复后全部 18 条，受管池 2 条，本机池 16 条，实例读取错误为 0。日常扫描检查 2 个已知目录，确认 1 个版本池。

内嵌工件 SHA-256 `6d5228e82a370055c7f68bdcfb204832c62b7ec58b96b9db28aebb17dc438ba9`，位于 `%LOCALAPPDATA%/YLMCL/dev-builds/<SHA256>/ylmcl-desktop.exe`。Windows ShellExecute 无参数打开，进程 RID 8192，已停在「游戏实例 → 全部实例」，证据 `<workspace>-ui-polish-2026-11-17/function-audit/default-launch.json`。同目录 `window-actual.json` 记录首页、筛选、实际实例设置、ATM10 的 479 个 Mod 和 0 条读取告警、Java 17/21/25 和 18 个选择器、本机账号与皮肤、诊断与历史及七个在线目录请求。Mojang 可浏览具体版本，Modrinth 五类资源查询和 Temurin 目录通过。

隔离 Windows 实机完成本地 ZIP 整合包导入安装、收藏筛选、固定 Java 17 与恢复自动、Mod 启停、ZIP 导出和样本 JVM 启动。诊断可读到样本输出并记录退出码 0。真实 Modrinth 资源包安装到隔离实例并校验 8,379,950 字节文件的 SHA-1。回环链接下载验证文件、进度及校验回执，设置实写验证重读。见同目录 `window-lifecycle.json` 和 `native-window-acceptance.json`。受影响 Rust 包 526 项、Tauri 11 项、前端 120 项、浏览器回归 8 条，Clippy 与格式通过。真人账号授权、CurseForge 凭据、其他类型的在线资源实装、真实 Minecraft 世界进入与保存退出仍分别待验。

## 上一轮全仓审查

全仓审查的 A1–A10、B1–B20、C1–C14 共 44 项已修复并集成本地 `main`。[修复与验收](../docs/CODE-REVIEW-2026-11-16.md#修复与验收)逐项记录当时的改动。当前自有文档、Rust wire、CLI、Tauri 和前端同步使用 Greenfield 契约。

审查基线为当时的 main `0e192e6b0401858b24ad7a593623051894dba343`、模块边界复核 main `f280469` 和完整产品候选 `0b5b0289a86686c73dd6c866278a80e32e21ac77`。[逐文件覆盖清单](../docs/CODE-REVIEW-COVERAGE-2026-11-16.md)记录 457 个在用路径与原始证据。修复树 `workspaces/ylmcl-audit-fixes` 的合并基线 `b9c1ad29cbb4ba346c43f1e7c887f9b5209089d3` 已核对保留原候选生产源码。主控负责实施、集成和验收，OMP DeepSeek V4.1 Flash（high）提供只读补丁意见。

## Java 管理交接

Java 管理的玩家流程已在候选树实现和验证。下列口径供后续验收与维护。

1. 扫描与清单。识别官方启动器、已配置版本池的已知运行时布局，补查 Windows 有明确 Java 路径的登记来源。入口先读缓存，首次没有清单时发起有界扫描。扫描、手动添加和下载安装进入同一张清单，按实际运行时去重，仅展示通过探测、本机可运行的 Java；探测失败可在扫描反馈中查看。已知环境紧接页标题，每条显示带版本号的 Java 图标、发行名称、完整构建号、架构、路径及“打开所在文件夹”“删除”。右侧按“重新扫描”“添加 Java”上下排列。删除实际安装，确认时显示版本、准确路径和已知的实例引用；系统登记安装交给原卸载程序，独立运行时只处理经核实的运行时根。操作成功后立即刷新清单，固定使用该路径的实例显示缺失。
2. 实例切换。复用实例封面与版本设置，按内容宽度一到三列，显示 MC/加载器与当前 Java 或所缺主版本。默认自动，同一处快速切换已探测的本地 Java。自动选择、缺失提示和下载推荐共用 Rust 需求解析，包内可信声明优先于原版继承信息，历史推断只补空缺。Prism 替换配置保留完整 `compatibleJavaMajors`；推荐受支持的 LTS 时不可扩大声明范围。旧 GTNH Java 8 发行包单独对待。
3. 安装选择。Java 下载区与实例绑定分离。独立选择 Java 主版本与具体发布版，显示 Eclipse Temurin 官方标识、发布时间和正式/测试渠道。适用架构有 JRE 时优先，无 JRE 时显示同主版本 JDK。实例的「下载 Java」只预填主版本。安装继续通过现有任务使用固定工件。
4. 启动缺 Java。桌面启动在创建进程前给出目标、需要的 Java 与原因，提供“下载并启动”“仍然启动”“取消”。下载校验并安装成功后重新检查并继续。仍然启动仅本次使用用户点选、已探测的本地 JVM，不改实例设置，无可用 JVM 时显示原因。原生与 CLI 共用需求和有效性判断，CLI 的非交互自动补齐行为单独保持。Forge/NeoForge 安装器 JVM 仍按 J3 单独处理。

## 代码与证据

- 全仓审查的产品修复为 `ea0d529d025751451aea2b3bc163cf3a844902b5`，本地 main 集成为 `4522a17469bedbe72fc4c1a46df94a1d31c1196a`。原始候选仍以 `codex/leader-pack-auth` 指向 `0b5b0289a86686c73dd6c866278a80e32e21ac77`，树为 `workspaces/ylmcl-pack-auth`。
- 修复验证通过根 Rust 817 项、独立 Tauri 11 项、前端 120 项、preview/native 构建、8 条浏览器回归、仓库工具 13 项和工件暂存 3 项。格式及根 Clippy 通过。
- 本轮内嵌工件 SHA256 为 `ce13ebd388af82033cb6bdecb84dd541aaf640a40bb5ed80ed9c330e34f44df1`。隔离原生 IPC 验收的 500 条历史记录配置在约 5.8 秒空闲期产生 0 次观察轮询，活跃摘要 66 字节。已通过任务持久历史查询、真实回环下载、Java 清单稳定性和设置契约，实际 RID 8192、退出 0。索引在 `<workspace>-audit-fixes-496cffc/native-ipc.json`。
- 先前 main 产品基线为 `a885ce699d776822832a1e56418278d65acd888c`，主仓治理切换提交为 `f73eb8b5a0b06209fdfddfafa666472e7e13d716`。布局与控制台候选为 `2b0d1b4`、玩家流程候选为 `11f942a`、首次 Java 实装基线为 `a4e01d7`。
- 前一轮 Java 工件 SHA256 为 `11f422243bc80a0ceae6baad5037525a46d89e0b147b9eb38d214de0eeb2c0ea`，在 `%LOCALAPPDATA%/YLMCL/dev-builds/<SHA256>/ylmcl-desktop.exe`。实际 Medium 8192、GUI 子系统、无控制台，采用仅对验证进程生效的不可达代理测试真实 Java 目录请求失败，图标仍可解码、提示可读并可重新查询，退出 0。证据为 `%LOCALAPPDATA%/YLMCL/jx/offline-help-LrHGbb/acceptance.json`。117 项前端测试以及 Java 断网及恢复、游戏目录失败和安装任务入口浏览器回归通过。全启动器的普通提示统一处理常见异常，任务技术日志保留诊断原文。
- 前一版工件 `37e4b444fa79425ca1268d26af5bf0bb71ed65a7f455374bfe5c8fa72d28cb85` 的证据为 `%LOCALAPPDATA%/YLMCL/jx/panel-aJs1hM/acceptance.json`，验证无控制台和三套 Microsoft Java 正式发行名称。IPC 浏览器回归验证 1320px 三列、900px 两列。
- Java：共享探测/清单/受管安装/游戏缺失补齐/CLI及原生入口已实现。Temurin17官方43,860,024字节归档校验通过；最终内嵌前端产物实际Medium8192、standard、无Vite，安装/卸载/缓存重装、重开识别和30秒响应后正常退出0。
- 玩家流程初版工件 SHA256 为 `0117d403c08ef718b9888fb185ffea975066beb87ec80db02ce39b6fbda7e5d6`。原生界面扫描命中真实 Java 17.0.8+7-LTS、21.0.7+6-LTS、25.0.1+8-LTS。删除真实 Java 17 隔离副本时保留原安装和相邻文件，通过实时 Temurin 目录查到 Java 17.0.21+9 的正式渠道及发布时间。受控实例验证自动 25 → 固定 17 → 自动 25。证据在 `%LOCALAPPDATA%/YLMCL/jx/accept-A3Vehq/java-native.json`。该工件的控制台问题见 [F19](FAILURES.md#f19--用隐藏控制台的启动验收覆盖双击场景)。
- 本轮 Rust App、CLI、Core、Contract 库测试、116 个前端测试及 IPC 浏览器回归通过，启动三选项有浏览器覆盖，真实启动决策有受控进程回归。外部已注册 MSI 未做实机卸载。OMP DeepSeek high 只读复核了删除边界，采纳 Java 8 嵌套运行时、安装注册和路径别名问题。
- 本地 GTNH 2.8.4 的 Prism 现代 Java ZIP `patches/net.minecraft.json` 声明 `[17,21,23,24,25]`，新版导入保留全表；此前已导入且只保留 17 的实例需要重新导入以读取原包声明。GTNH 2.9.0 `43cba59` 的 Java 17 历史世界证据见[旧路线快照](../docs/archive/2026-11-15-workspace/candidate/docs/ROADMAP.md)，Java 25 进入世界与保存退出待验。
- 下载引擎D0–D7/OPT2已有交付与受测验收，历史见本轮档案；不是新待办。旧世界证据绑定`98bf8d2`，不自动升级到Java候选。

## 未完成与下一步

1. 继续真实整合包与原版游戏启动验收，包括 GTNH Java 25 和本轮桌面“下载并启动”的实装闭环。Windows 注册安装卸载另用隔离样本验证。
2. Java J3：Forge/NeoForge安装器独立JVM需求与自动补齐；目前显式选择可用，不能拿游戏版本或classfile下界当完整兼容声明。
3. Java J5：8/16/21/25实装、实际任务中断恢复、版本设置切换、原版/旧Forge/现代加载器代表组合。Java16 JRE目录为空，但JDK16.0.2+7有目录证据；不能写成Java16完全无来源。
4. 用户手动操作游戏窗口；进入世界与保存退出须实际确认。当前不推送、不发布、不将Java整包标完成。

## 本轮归属与在途

主控负责实施与最终验收，目前无在途子任务。子代理的平台与模型由用户指定，在收到新指令前保持 **OMP MCP / DeepSeek V4.1 Flash（deepseek-flash）/ high**。

接手以 `node scripts/brief.mjs` 读取的实际 HEAD 和未提交状态为准。

## 上轮工作区清理

该轮维护工具回归 13/13，档案与链接检查通过。回收约 28.84 GB 可再生缓存，退休 37 棵 checkout，保留 5 棵独立未交或外部历史树并关闭旧规则入口。保存的分支、补丁、ignored 数据和结果索引见[归档结果](../docs/archive/2026-11-15-workspace/RESULTS.md)。

OMP的DS high已复核本轮核心协议和工具；采纳了档案默认搜索排除及主仓识别修正，来源原始SHA是溯源记录、归档SHA是自动验证，不混称两者全部自动复验。
