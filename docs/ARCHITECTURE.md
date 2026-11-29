# 当前架构与维护入口

本文说明现有代码的职责与依赖。两端的阶段计划统一从[产品路线](ROADMAP.md)进入。

Greenfield：当前只有一代程序自有格式。直接同步Rust/CLI/Tauri/TS，不为未发布旧接口维护迁移、双写或回退。Minecraft旧版本、外部整合包及第三方来源格式是实际兼容需求；用户输入、下载文件、网络和普通磁盘失败只在相应边界处理。可信内部数据不层层防御，不为假设的未来状态造注册中心/状态机。

## 依赖方向

React → 固定 Gateway/DTO → Tauri → AppService。CLI → 同一 AppService。app 组合 core、orchestrator、download、storage，负责运行事实到 wire 的投影。contract 定义 wire 形状和输入校验。Tauri 在独立 workspace 验证。

- core：版本图、LoaderAdapter/Registry、规则、安装/启动计划、持久实例 schema。
- storage：校验、原子文件、事务、CommittedInstall 收据、内核 FileLease。
- download：下载/重试/源健康、内容缓存和 GC。不能决定实例是否安装成功。
- orchestrator：单次安装的事务与 natives 发布顺序，复用下载及存储原语。新版本差异先落 core 的来源/格式/加载器/运行时/布局边界。
- app 的 `install` 解析一次版本并使用同一计划生成启动标记与安装收据。`job` 持有当次执行和终态，`tasks` 持久化配方、恢复事实和结果。`instances` 持久化实例，`version_service` 统一校验版本设置，`runtime` 持有进程、运行账本与互斥。账号索引、认证网络、凭据由 `accounts`、`auth`、`credentials` 分别持有。
- 前端使用固定 Gateway 读取视图和提交选择。全局下载浮窗只观察活跃摘要，下载中心按需读取历史、详情和共享来源诊断。演示页面的样本由 preview 构建使用。

## 状态与资源所有权

- Windows 桌面壳在受管 JVM 启动后等待该进程的可见游戏窗口。选择关闭窗口时，确认游戏窗口出现才销毁 WebView，并保存当时的页面路由。选择保留时继续保留窗口。启动阶段由 AppService 和桌面壳通过单个 IPC 通道报告，日志沿会话日志读取。进程监督器继续持有 Child、日志和运行租约，经一次性通道通知桌面会话结束。最后一个受管游戏退出后宿主重建已关闭的窗口并恢复页面路由。窗口销毁时回收 mimalloc 空闲页并请求操作系统修剪工作集。
- 安装器通过共享 HTTP 客户端与现有全局和单来源预算下载。物理文件流以 `buffer_unordered` 并发准备，事务按有界通道消费已就绪文件。已知长度且带受支持校验和的小文件（至多 64 KiB）使用完成式 I/O 写同卷临时文件，校验、同步成功后再原子发布。单 HTTP 数据块可直接移交底层驱动；多块响应需拼接。大文件和断点续传走流式写入和已有检查点。
- 客户端由 Zustand 选择器订阅所用字段，本地 Mod 页面按需加载 React Virtual。服主端使用同一 TanStack 虚拟化引擎的独立核心，随签名包分发。日志归类在管理器内完成，原始 stdout/stderr 与显示尾部分别保存。
- 事务落盘可并行发布最多八个路径由自身 SHA-1 唯一决定的 asset object。每个文件独立保存原有备份和应用记录；同批写入全部结束后才执行回滚或继续发布。实例 JSON 永远最后提交。

- 一个 AppService 同时执行一个游戏安装。下载任务和安装流水线显式接收 Job，取消、暂停和提交使用同一执行上下文。终态写盘并归还租约后发布下载摘要变更，退订释放观察者。
- 业务事实通过窄 FactSink 在有损队列前记录；显示事件允许合并。最终失败列表来自安装结果，status 可恢复事实。
- 取消与 Committing 用原子阶段门竞争；CLI 信号、GUI 和关闭收尾使用同一门。提交开始后等待完成，不能把已提交改成取消。
- 安装事务先留下 durable Committed，再收尾 natives，最后清理事务收据。收据丢弃不会自动删除恢复证据。
- 同一个 canonical game_dir 的实例/旧路径入口使用同一运行 key、锁和账本。runtime 持有 Child 到退出；重开只能观察历史进程，不凭 PID 杀进程。
- 缓存的 `.lease` 由内核释放持有权。安装持共享使用租约，后台维护在取得独占租约后枚举并锁定待删 blob。启动器设置控制共享实时网络预算，作业参数控制自身准备窗口。
- 账号索引有持久代次，写索引、发布凭据、移除和重开对账共用账号文件租约；刷新单飞管进程内网络请求，代次管跨入口迟到响应。短期令牌仅在内存按单调时钟续期，refresh credential 仅以 CurrentUser DPAPI 密文落盘。
- 关闭桌面取消在途认证、拒绝新的任务并等待下载与安装写盘，已运行游戏默认独立存活。已经进入准备阶段的启动仍有独立的生命周期。

## 约束与热点

用源码 ARCH(...) 注释定位仍需小心的扩展点：

- INSTANCE-STORAGE 按稳定 ID 点查实例文档，列表枚举单独处理。Java、内存和隔离偏好来自同一个 `instance.json`，安装收据记录实际布局。当前恢复在持有该游戏根租约时读取 `<game>/.ylmcl`。
- COMPAT-MERGE：原始库的持久保留与有效 classpath 替换是两个视图。新增 loader 覆盖前证明二者有效产物一致，不分别在壳补丁。
- JAVA-LEGACY：缺 javaVersion 的旧版本回退尚有历史前缀逻辑；新/奇怪版本需由 adapter 声明要求，不能不断扩张前缀表。
- RUNTIME-IDENTITY：历史记录仍以 PID 作保守存活观察；进程创建身份尚未持久化。增加重接/停止前必须补足，当前未知/复用会保守阻止重开，不误杀。
- DETACHED-LOG 在监督期间检查日志身份、长度和修改时间，分块处理追加内容并应用 8 MiB 上限。公共日志尾部仍会脱敏。直接继承的句柄由游戏进程持有，启动器退出后持续维护随监督结束。
- INSTALL-PIPELINE：orchestrator 仍是较大的事务编排体；先提取内聚的阶段函数再增加布局分支，不另造第二套安装状态机。单纯按行数拆文件不等于降低耦合。

微软认证、加载器实际安装、Java 自动下载、全流程导入及服务端套件继续沿 ROADMAP；服务端依赖不加入客户端默认图。没有证据的全版本/多平台支持不对外宣称。

## 客户端工程的新增边界

版本目录读取保留本地文件夹身份，固定的文档链沿 `VersionGraph` 与 `LoaderRegistry` 合并成一份环境解释。安装从中筛选有取得依据的材料。启动保留有序 classpath，在最后一步绑定本机目录和身份。仅声明 Maven 坐标的库可以出现在 classpath，安装不会为它构造一个虚假的下载请求。[解析入口](../crates/ylmcl-core/src/install_plan.rs)

启动记录属于 app，进程和日志仍由 runtime 管理。目录翻页分别拥有各来源的请求与游标。窗口接收的进度按尝试编号更新，页面重建后可以按实例和记录编号查回。私包修复只对有依据的文件执行玩家确认过的补回，另一个压缩包可以作为独立实例试装。材料发布详情与边界见[当前接口](INTERFACES.md#客户端安装与玩家记录)。

## 验证入口

检查命令见[开发与验证](DEVELOPMENT.md)，golden 的独立来源见[fixtures 说明](../fixtures/README.md)。

## AI 修改前速查

本轮资源接点：`resource_source`只翻译来源类别/文件/依赖；`resource_install`拥有收据、目标目录及受管操作；`install::file_download_config`统一资源与整合包的下载偏好。隔离/运行锁沿`instances/runtime`，不能在React补路径或依赖规则。CLI/Tauri同调AppService；世界列表是该用例的只读投影。人物`inventory`仅负责GUI坐标/投影，`scene`复用同一网格/GPU资源，不引入游戏业务。

完整跨模块接口索引见 [INTERFACES](INTERFACES.md)。源码 ARCH-BOUNDARY 标记各层的入口不变量，ARCH(...) 标记待维护热点。必要功能继续内建，内部职责独立。

改动公开契约时，沿 contract → AppService → CLI/Tauri → TS 消费者核对字段、错误和失败恢复，验证实际受影响的入口。
