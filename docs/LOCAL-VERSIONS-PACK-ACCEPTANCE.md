# 本机版本库与版本设置终验

## 主控复验与接收

2026-11-08，leader 以 `93bebe9` 为基线，引入审查候选 `64952ef` 的产品文件，在独立树完成导航、布局和启动链重构。终验产品提交为 `2635c6d50b4eb2311b3e244a1623045f1a50564f`，通过本包已实现范围的本地验收。原生验收程序 SHA-256 为 `f1c962f99df51cbd3d311293dbba9c70409b37e89f8a07f71fbd684dd8b21e92`。

版本选择与设置复用同一窗口。点版本行选择游戏，点齿轮进入该行的四栏设置，返回保留版本池与展开状态。概览按用户确认加入「启动选项 → 自定义信息」。实例设置使用显式保存，沿用 YLMCL 的主题及图标。交互核对参考 [PCL2 主窗口导航](https://github.com/Meloong-Git/PCL/blob/main/Plain%20Craft%20Launcher%202/FormMain.xaml.vb#L1335-L1440) 和 [版本行操作](https://github.com/Meloong-Git/PCL/blob/main/Plain%20Craft%20Launcher%202/Pages/PageSelectRight.xaml.vb#L70-L174)。

| 范围 | 实际结果 |
| --- | --- |
| Rust、前端与原生构建 | Rust workspace 753 通过、0 失败、1 忽略，fmt 与 Clippy `-D warnings` 通过。前端 111 通过，原生和预览生产构建通过，6 组浏览器 IPC 回归通过。独立 Tauri lib 7 项和 bin 2 项通过。最终 JAR 识别修补后重新运行了 Rust 全量回归并重建原生程序。 |
| 首扫、手动添加与版本池 | 最终构建首次后台扫描在实际根中找到可安装 Mod 13 个、原版 2 个、错误版本 1 个。核对 ATM10 两个真实 NeoForge 版本、旧 Forge 的实际版本和 JAR、整合包自带的 GIF 封面。通过原生目录选择器添加独立原版根后，左侧立即显示可切换的新池。手动扫描到「扫描已取消」，两池保留。重开后两池仍在，首次扫描未再次触发。 |
| 原版、窗口设置与脚本 | 独立原版 1.20.1 实际进入新世界，窗口标题及主菜单和 F3 的自定义信息生效。最终构建另由概览导出含中文、空格、`%`、`!` 的 `.cmd`，执行后进入带指定标题和自定义信息的原版主菜单，点击退出返回 0。 |
| Fabric 与 Mod | 独立 Fabric 1.20.1 / 0.15.11 在普通用户目录冷启动并完成重映射。原生列表展示 Sodium 实际图标，禁用后图标变灰、名称划线，游戏日志不加载该 Mod。启用对照组实际加载 Sodium 0.5.13 并进入世界。公开来源的实际更新与错误 SHA-1 保留旧文件复用下方历史证据，更新事务路径未改变。 |
| 自动进入服务器 | 离线 1.20.1 副本使用保存的地址直接进入回环测试服。服务端记录 `RefitGuest` 已生成玩家并收到客户端的传送确认，过程中未在多人菜单点连接。 |
| 删除与基础导出 | 验证受管删除只处理确认的实例目录，保留相邻实例与活动运行锁。ZIP 实际解包含清单与已启用的 Sodium JAR。 |
| SSD 实机观察 | 最终程序首屏探针首次 1.043 秒，已有目录重开 1.008 秒，首次后台扫描访问 87,168 个目录。另在同一台 SSD 用 CLI 的共享 AppService 做三次暖缓存单路扫描，每轮 86,336 个目录，深扫耗时 14.846、14.852、15.172 秒。 |

实际用户游戏目录用于发现和显示。启动、脚本、Mod 和 ZIP 操作使用独立副本。有效本地证据保存在主树 `target/leader-local-versions-refit/`，包括构建哈希、日志和测试数据截图。实际程序从普通用户构建目录运行，低完整性开发目录的原生启动记录单独保留。

### 交付边界

- 内存管理接通跟随全局、标准 G1GC 和不指定。两种 ZGC 与调优 G1GC 保留分类，启动前内存优化和旧 Java 辅助机制留待单独实现。基础导出生成 ZIP，逐项内容选择与其他格式保留接口。
- 自定义信息沿游戏支持的版本标签显示。Minecraft 26.1 起该显示已从游戏中移除，界面注明适用范围。实际效果验证覆盖 1.20.1。[PCL2 自定义信息启动参数](https://github.com/Meloong-Git/PCL/blob/main/Plain%20Craft%20Launcher%202/Modules/Minecraft/ModLaunch.vb#L1463-L1477)
- 本轮真实进入世界覆盖原版和 Fabric，已有 Forge 与 NeoForge 整合包验证到发现、分类和封面。正版公网登录、冷缓存 SSD 分布和磁盘读延迟没有本轮实测结论。

## 历史记录 · 候选 64952ef

### 结论

2026-11-08，leader 在专用集成树对终候选 `64952ef` 的裁定为 **不通过，不接入产品 main**。

候选已接入 `codex/local-versions-integration` 的合并提交 `76bc8f7e7b7070d38baa08d9f04f9ea55f809655`，但该提交只属于集成候选树。`crates/`、`frontend/` 与 `docs/INTERFACES.md` 和 `64952ef` 一致。此次不推送、不发布，也不把测试或进程启动替代真实游戏结果。

阻塞项是 LV-L2 的 `window_title` / `custom_info` 只完成持久化，未进入实际启动链。专项计划要求可操作设置以真实运行效果交付，因此不能以现有自动化和其余实测抵消该缺口。

### 验证对象与证据位置

- 产品候选：`64952ef`；审查记录的产品指纹为 `360b6c95…`，原生 exe SHA-256 为 `671c180e…`。
- 主控集成：`76bc8f7`；基线为 main `f1d523b`。
- 主控本地日志、测试副本、JAR、ZIP 与截图：`target/leader-local-versions-acceptance/`。
- 审查窗口与组装证据：`target/review-probes/local-versions/` 的 `CANDIDATE.md`、`candidate5-info.json`、`ui-evidence/FINAL-UI.md`。
- 用户真实实例和世界未用于写操作。原版实测从历史测试实例复制运行文件，排除了旧存档、日志、截图与运行锁。

### 已通过

| 范围 | 实际结果 |
| --- | --- |
| Rust | 使用 `NATIVE-RUNBOOK` 的进程级 TMP/TEMP 与 debug=0 恢复参数，750 passed / 0 failed / 1 ignored；fmt 与 workspace all-targets Clippy `-D warnings` 通过。覆盖审查此前归因于宿主 145 的 20 项。 |
| 前端与仓库 | 前端 111/0，TypeScript/Vite 生产构建通过；仓库 Node 28/0、265 个链接无错误、原生暂存 3/0。 |
| 候选原生构建 | 审查绑定候选的 Tauri lib 7/7、bins 4/4 与 native build exit 0；集成树产品文件未变，复用该证据。 |
| 真实窗口 | 审查验证版本库、原生目录选择器添加、三类分组、设置保存落盘、删除预览取消及扫描中 UI 可操作。主控另直接观察到真实外部池的可装 Mod、原版、错误版本行及封面/原因。 |
| 外部原版启动 | 独立 1.20.1 测试根登记后实际创建并进入 `LV Acceptance World`，保存退出；第二次启动也到主菜单并退出。两条会话均为 `natural_exit`、退出码 0，新世界 `level.dat` 已落盘。 |
| 启动设置 | 实际 Java 17 进程包含 `-Xmx2048M`、G1GC 和自定义 JVM 属性；启动前命令在真实游戏工作目录生成预期标记。 |
| 本地 Mod 与导出 | 双根同名实例 ID 独立；坏继承/非法 JSON 有具体原因；共享根拒绝写入且未生成文件；隔离实例的真实 JAR 元数据、启停和删除通过。ZIP 已实际解包，只含清单、配置和启用的 Mod，不含存档或日志。 |
| 公开来源更新 | Modrinth Sodium 0.5.11 安装后，更新检查匹配 1.20.1/Fabric 并给出 0.5.13。错误 SHA-1 被拒绝且旧文件保持原 SHA-1；正确更新后新字节 SHA-1 为 `bcdbf37d…`，收据切换到 `OihdIimA`。原槽位文件名保留符合稳定行身份设计。 |

### 阻塞问题：窗口标题与自定义信息未生效

在独立原版实例中保存了 `window_title=YLMCL LV Acceptance` 与 `custom_info=LV Acceptance`。设置读回一致，但真实游戏主菜单和世界内窗口仍显示默认 `Minecraft 1.20.1`；实际进程命令行也没有这两个值的消费。

源码核对中，这两个字段只出现在 contract、CLI 和 `app/version_settings.rs` 的持久化/测试路径，`app` 的启动组装与 `core` 启动规则没有消费者。证据为 `game-settings-get.json`、`game-process.json`、`game-default-title.png`、`game-world.png` 与 `game-sessions-final.json`。

这不是“字段已保存”即可通过的展示功能。需要 leader 的 LV-L2 修复交出新 SHA，再由质量按真实窗口复验。

### Fabric 与其它未验边界

- Fabric 1.20.1 的真实父版本补全与官方 profile 补全均成功，事务提交完成。实际启动在 Fabric 0.15.11 重映射客户端时以 `client-intermediary.jar.tmp can't be written` 退出 1，尚未进入游戏。
- 为排查该失败，已改用短路径（目标输出路径 196 字符）、可写的进程级 Temp，并保留而非删除不完整临时 JAR；目录直接写入探针成功。失败仍未消除，因此目前只记录为宿主/Fabric 重映射边界，不归因为候选业务缺陷，也不宣称游戏内 Mod 启停通过。
- 实际 `.cmd` 执行、原生扫描取消最终状态、自动进入受控服务器仍未完成。CLI 的跨进程取消不是承诺：进程退出即停止扫描任务，不能用两个独立 CLI 进程的结果冒充原生取消。
- 额外交互窗口曾出现黑屏/白屏并正常关闭；已有候选窗口和审查独立窗口有可用证据，该现象不单独归因为产品缺陷。
- 机械盘、干净 Windows、第二用户及既有发布边界未因本轮实测改变。

### 当时的下一接点

1. leader 在 LV-L2 修复并提交窗口标题/自定义信息的真实生效路径，明确各版本适用范围，交可消费 SHA。
2. ds-reviewer 在现有质量树复验该修复，并继续 `.cmd`、扫描取消终态及可复现的 Fabric/游戏内 Mod 对照。
3. 新候选复用未被后续改动影响的证据；只有阻塞项关闭后，leader 才重新裁定产品 main 接收。
