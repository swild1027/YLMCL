# 本机版本库与版本设置终验

## 结论

2026-11-08，leader 在专用集成树对终候选 `64952ef` 的裁定为 **不通过，不接入产品 main**。

候选已接入 `codex/local-versions-integration` 的合并提交 `76bc8f7e7b7070d38baa08d9f04f9ea55f809655`，但该提交只属于集成候选树。`crates/`、`frontend/` 与 `docs/INTERFACES.md` 和 `64952ef` 一致。此次不推送、不发布，也不把测试或进程启动替代真实游戏结果。

阻塞项是 LV-L2 的 `window_title` / `custom_info` 只完成持久化，未进入实际启动链。专项计划要求可操作设置以真实运行效果交付，因此不能以现有自动化和其余实测抵消该缺口。

## 验证对象与证据位置

- 产品候选：`64952ef`；审查记录的产品指纹为 `360b6c95…`，原生 exe SHA-256 为 `671c180e…`。
- 主控集成：`76bc8f7`；基线为 main `f1d523b`。
- 主控本地日志、测试副本、JAR、ZIP 与截图：`target/leader-local-versions-acceptance/`。
- 审查窗口与组装证据：`target/review-probes/local-versions/` 的 `CANDIDATE.md`、`candidate5-info.json`、`ui-evidence/FINAL-UI.md`。
- 用户真实实例和世界未用于写操作。原版实测从历史测试实例复制运行文件，排除了旧存档、日志、截图与运行锁。

## 已通过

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

## 阻塞问题：窗口标题与自定义信息未生效

在独立原版实例中保存了 `window_title=YLMCL LV Acceptance` 与 `custom_info=LV Acceptance`。设置读回一致，但真实游戏主菜单和世界内窗口仍显示默认 `Minecraft 1.20.1`；实际进程命令行也没有这两个值的消费。

源码核对中，这两个字段只出现在 contract、CLI 和 `app/version_settings.rs` 的持久化/测试路径，`app` 的启动组装与 `core` 启动规则没有消费者。证据为 `game-settings-get.json`、`game-process.json`、`game-default-title.png`、`game-world.png` 与 `game-sessions-final.json`。

这不是“字段已保存”即可通过的展示功能。需要 leader 的 LV-L2 修复交出新 SHA，再由质量按真实窗口复验。

## Fabric 与其它未验边界

- Fabric 1.20.1 的真实父版本补全与官方 profile 补全均成功，事务提交完成。实际启动在 Fabric 0.15.11 重映射客户端时以 `client-intermediary.jar.tmp can't be written` 退出 1，尚未进入游戏。
- 为排查该失败，已改用短路径（目标输出路径 196 字符）、可写的进程级 Temp，并保留而非删除不完整临时 JAR；目录直接写入探针成功。失败仍未消除，因此目前只记录为宿主/Fabric 重映射边界，不归因为候选业务缺陷，也不宣称游戏内 Mod 启停通过。
- 实际 `.cmd` 执行、原生扫描取消最终状态、自动进入受控服务器仍未完成。CLI 的跨进程取消不是承诺：进程退出即停止扫描任务，不能用两个独立 CLI 进程的结果冒充原生取消。
- 额外交互窗口曾出现黑屏/白屏并正常关闭；已有候选窗口和审查独立窗口有可用证据，该现象不单独归因为产品缺陷。
- 机械盘、干净 Windows、第二用户及既有发布边界未因本轮实测改变。

## 下一接点

1. leader 在 LV-L2 修复并提交窗口标题/自定义信息的真实生效路径，明确各版本适用范围，交可消费 SHA。
2. ds-reviewer 在现有质量树复验该修复，并继续 `.cmd`、扫描取消终态及可复现的 Fabric/游戏内 Mod 对照。
3. 新候选复用未被后续改动影响的证据；只有阻塞项关闭后，leader 才重新裁定产品 main 接收。
