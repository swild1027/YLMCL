# Forge 1.20.1 固定世界视图 · 开发预览

验证基线为 Windows 本地卷、Java 17、Forge 47.4.0；不需要管理员权限或玩家端组件。[工作台的在线取点入口](../../docs/WORLD-POINTS.md)使用随源码提供的可重复构建 JAR，SHA-256 为 `d2eaeea8fd5b43e17f2ee54bd3f9ca65511056116bd34a2678519c337bccc945`。游戏进程不写 rustic 仓库，管理进程不扫描正在运行的存档。下文保留独立开发探针的用法，工作台用户无需执行。

## 本地运行

1. 用已有 Forge 47.4.0 安装的 `libraries` 和 JDK 的 `javac.exe` 构建：
   `uv run build.py <libraries绝对路径> <javac.exe绝对路径> <新的输出jar>`。将 JAR 放进**测试服**的 mods，客户端不安装。构建产物只含适配器与许可证，不打包游戏或整合包。
2. 在仓库根目录构建专用套件：`cargo build --locked -p ylmcl-server-suite --features forge-capture-preview`。使用独立管理数据目录（不能位于服务端目录中）。
3. `node preview.mjs prepare <预览exe> <管理目录> <测试服根目录>`，后三项均为绝对路径。将输出的整个 `-Dylmcl.capture.session=...` 当作**一个 JVM 参数**加到测试服启动命令中，正常开服。没有参数，组件不参与取点。
4. 玩家在线时运行 `node preview.mjs take <预览exe> <管理目录> <测试服根目录>`。它只提交一次取点，返回回退点 ID、逻辑大小和新增打包字节。取得固定视图后如果入库失败，按输出任务号运行 `node preview.mjs finish <预览exe> <管理目录> <测试服根目录> <任务号>`，不重新取点。
5. `node preview.mjs list <预览exe> <管理目录> <测试服根目录>` 查看取点时间、ID、文件数和新增打包字节。`node preview.mjs restore-copy <预览exe> <管理目录> <测试服根目录> <回退点ID> <新目录绝对路径>` 完整读回到新目录。不会覆盖原服。始终用同一个预览 exe 和管理目录；原备份计划仍由其原组件控制，此预览**不代表完成接管**。

## 捕获协议 v1

- 一次请求是一个 32 位小写十六进制随机号。控制器通过同目录硬链接原子投递，不覆盖另一个请求；**没有使用世界文件硬链接**。游戏端每 10 tick 检查一次、认领任务，超过 15 秒尚未认领则拒绝取点。
- 服务器在 tick 结束处调用包含玩家数据的完整 flush，在游戏线程尚未继续推进时把活动世界复制到独立的 `building`。再次遍历活世界，对照目录成员、普通文件和每个字节。只跳过世界根的 `session.lock`，拒绝重解析目录和非普通文件。检查通过才把整棵目录原子改名为 `ready`。从未关闭自动保存；失败不需要补发 save-on。
- 工作区来自独立登记目录，不接受 RPC 指定任意数据源。Rust 验证任务号、原世界路径、世界范围、成功发布状态和游戏侧时间，再读取固定视图。重新读取内容做分块，匹配的数据块仍不重复写入。回退点时间取自游戏侧，不是仓库处理完毕的时间。
- 成功入库后清理该任务的整世界临时副本；`stagingRetained: true` 表示点已保存但清理失败，可用同一任务号重试。小回执保留。正常捕获失败会在后台清理未发布副本；进程被强杀可能留下未发布的任务目录，不会自动当成可恢复点。

**性能边界：** 这是有明确游戏线程边界的全量复制基线，不是写时复制。在取点过程中需要一份世界大小的临时空间，并要读取整个世界。5 秒是主动检查的放弃阈值，不是 Windows I/O 或游戏保存一定能在 5 秒内返回的保证。不能阻止不遵守游戏保存边界的模组后台线程写入，也不包括外部数据库、世界之外的插件文件、其他并列世界或整服配置。不能仅凭一次双读一致就宣称任意模组事务安全。

**来源：** Forge 取世界根、tick 事件及保存调用参考 [Advanced Backups 的 Forge 1.20 适配](https://github.com/HeatherComputer/AdvancedBackups/blob/01d74672e44b67ceb5e4bd0a18b861ebe0bfcaf0/forge/1.20/src/main/java/computer/heather/advancedbackups/AdvancedBackups.java)。采用其 BSD-3-Clause 许可并随 JAR 保留原文；不包含上游调度、归档、客户端通信和恢复代码。
