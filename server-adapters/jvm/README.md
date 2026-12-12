# 通用本地服在线取点组件

**版本号用于说明测过什么，不用于决定能否取点。** 工作台只内置这一份 Java 8 字节码的 JAR；不依赖加载器 SDK、Fabric API、Git、管理员权限或玩家端 Mod。启用后作为启动参数传入；在类加载时对已识别的保存方法加入观察调用。不改磁盘上的游戏文件、不向已经运行的进程附加、不开监听端口。Java 8 字节码兼容不等于旧服具有保存契约。

## 运行时契约

1. 从当前 JVM 已加载的类中找到 Fabric Loader 的服务端实例、Forge/NeoForge 的生命周期入口，或 Bukkit/Paper 的服务端包装。在含有兼容层的整合包中，类存在但接口不实现或没有实际实例，并非整个服务器不支持；优先使用能返回真实实例的原生生命周期入口。没有拿到真实的 MinecraftServer 和执行队列，不建立能力连接。识别安装器 JAR 或看到版本号仅意味着可尝试，不能替代这一步。
2. 只解析语义和签名已知的操作（官方命名、Fabric intermediary、Forge SRG 等），不猜测同签名的任意方法。验证能获取真实世界根、执行完整保存、取得驱动服务器的线程。早期实现若没有统一保存调用，则必须同时有玩家保存和世界同步 flush，两者缺一不可。
3. 经服务器自己的队列提交任务，在实际游戏线程上核对身份和顶层两 tick 之间的任务处理位置；不在 tick 内部或嵌套保存中创建视图。通过探测才写出本次运行的 `capable` 回执。新发行版若仍提供同一契约，不需要为它重新打包；若接口、线程模型或运行边界变了，宁可只提供停服取点。没有全局线程边界的 Folia 不用该方案。
4. 每次捕获重新枚举活动世界，保存后核对集合没变，将玩家、维度和其他世界内普通文件复制到独立目录，复读核对内容和目录成员后，一次发布所有世界。Bukkit/Paper 有多个并列世界时使用实际世界目录，不靠 `_nether` 后缀猜。Rust 核对所有来源都属于本机登记的实例、没有遗漏或多余世界，再交给同一套分块仓库。

5. **save-v2** 另外要求本次完整保存覆盖引擎中的每个活动维度；观察已知写入方法的进入与正常返回，等待已适配队列，校验游戏提交的 NBT、区域写入与冻结文件，最后将请求、时间、范围和内容摘要交给管理器。引擎返回值、文件时间、日志文字都不是充分证据。旧进程没有新协议，需正常重启。实现和边界见[复核记录](../../docs/research/STAGE3-SERVER.md#save-v2)。

**已知边界：** 世界必须在工作台能管理的本机范围内；不捕获外部数据库或保证不配合保存的异步模组事务。不能证明保存边界、发现链接或超出暂停预算，就不从活动目录拼凑备份。固定时仍会占用游戏线程和临时磁盘，并非写时复制或无感快照。该组件不自动接管第三方定时备份。纯原版、只持面板权限的服不因本改动而安装组件。

## 构建和验证

### 两种游戏资产

只对 Cobblemon 和 BEconomy 扩展取点协议；没有对应的运行组件时仍走原来的世界捕获流程。新点的任务回执只写存储类型，不记录连接地址、密码或完整配置。经验证的实现是 Cobblemon 1.8.4 的内置文件工厂（NBT/JSON）和 BEconomy 1.6.0 的本地 JSON 模式，不把版本号当作已同步的证明。Cobblemon 有多个工厂、自定义后端或不能解析接口时标记未核实。重点是派对/PC：不能只复制尚未定时刷新的旧文件，也不能在捕获时清空原模组的脏状态。BEconomy 的世界外账本使用独立引擎快照并加入同一个点；整理仓库时仍保留被引用的账本快照。

原位恢复的独立选择见[世界回退点](../../docs/WORLD-POINTS.md)。MongoDB、SQL 服务和本机 SQLite 账本均**没有在此模式下做数据库快照或原位写回**；跨服交易、第三方并发写账不在本轮一致性证明之内。

真实模组实验使用 `scripts/hot-backup-lab/mod-assets.mjs`，参数依次是绝对路径 scratch、套件 exe、Java、准备好的 1.21.1 Fabric 服、测试专用 probe JAR，以及 nbt/json。probe JAR 用 JDK 编译同目录 `AssetProbe.java` 及本目录 `Bindings.java` 的临时副本；两个副本的包名均替换为 `org.ylmcl.capture.qa`（与引导加载器隔离），manifest 的 Premain-Class 为 `org.ylmcl.capture.qa.AssetProbe`；不随产品分发。实验用虚拟训练师、真实模组 API 和两次取点，在还原后重新启动模组读回同一 UUID 的宝可梦位置和余额；不是第三方数据库测试。

- `uv run build.py <JDK17的javac.exe> <新输出.jar> <asm-9.9.1-sources.jar>`。从 [Maven Central](https://repo.maven.apache.org/maven2/org/ow2/asm/asm/9.9.1/asm-9.9.1-sources.jar)取得 core 源码；构建器在解包前核对 SHA-256，只重定位包名和兼容 Java 8 的 Deprecated 注解。不依赖游戏 JAR。固定条目和时间戳，用同一编译器可重复构建。
- `node scripts/hot-backup-lab/portable.mjs <scratch> <套件exe> <矩阵JSON> <既有测试EULA> <case名字...>`：每项包含 `src`、`java`、`type`；Fabric 类型使用安装器的 launcher 和 server.jar；Forge/NeoForge 的 `type=forge` 带 `args`（安装器标准 win_args 路径）；Paper 带 `jar`。每项新建隔离回环测试服，正式 RPC 启用/开服，取得真实能力回执，跨维度更改方块、在线留点、完整恢复到新目录，再开服读取标记。不要以矩阵配置代替产品能力探测。
- `scripts/hot-backup-lab/fabric.mjs` 独立验证 Fabric 26.3：复用脱敏配置中的少量世界/白名单设置，在线移动物品、切换维度，由实际客户端重进两个恢复副本。设置 `YLMCL_TEST_AUTHLIB` 另行测试已校验的官方 authlib-injector 1.2.8、online-mode=true 和只提供元数据的回环服务；不使用真实账号或正式服端点。
