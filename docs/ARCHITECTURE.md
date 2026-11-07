# 当前架构与维护入口

范围：内建客户端能力与可维护的内部边界。现行阶段计划只在 ROADMAP；本文件解释代码归属，不维护第二份路线。

Greenfield：当前只有一代程序自有格式。直接同步Rust/CLI/Tauri/TS，不为未发布旧接口维护迁移、双写或回退。Minecraft旧版本、外部整合包及第三方来源格式是实际兼容需求；用户输入、下载文件、网络和普通磁盘失败只在相应边界处理。可信内部数据不层层防御，不为假设的未来状态造注册中心/状态机。

## 依赖方向

React → 固定 Gateway/DTO → Tauri → AppService。CLI → 同一 AppService。app 组合 core、orchestrator、download、storage；领域/文件/下载层不引用壳。contract 对现有内核结果提供 wire 投影，不拥有任务。Tauri 是独立 workspace，根 Rust 检查不包含它。

- core：版本图、LoaderAdapter/Registry、规则、安装/启动计划、持久实例 schema。
- storage：校验、原子文件、事务、CommittedInstall 收据、内核 FileLease。
- download：下载/重试/源健康、内容缓存和 GC。不能决定实例是否安装成功。
- orchestrator：单次安装的事务与 natives 发布顺序，复用下载及存储原语。新版本差异先落 core 的来源/格式/加载器/运行时/布局边界。
- app：lib 管任务门面；install 管一次用例；job 管权威终态/快照；instance_service 组合实例用例；instances 管持久文件；launch 只准备命令/检查 Java；runtime 拥有 Child、运行账本与互斥。accounts/auth/credentials 分别拥有账号索引、认证网络和秘密字节，auth_service 组合其生命周期。
- frontend：NativeInstances 是真实实例表单，NativeRuntime 是观察器，NativeConnection 是安装任务观察器；NativeAccountDialog/store 只展示安全 DTO 与交互状态；演示页面/存储保留在 preview 模式。

## 状态与资源所有权

- 一个 AppService 同时接受一个安装任务；任务完成由 Job 写一次终态。成功/失败/取消及受保护流水线panic共用该终态；外层清理panic兜底仍见R23限制。订阅断开仅释放观察者。
- 业务事实通过窄 FactSink 在有损队列前记录；显示事件允许合并。最终失败列表来自安装结果，status 可恢复事实。
- 取消与 Committing 用原子阶段门竞争；CLI 信号、GUI 和关闭收尾使用同一门。提交开始后等待完成，不能把已提交改成取消。
- 安装事务先留下 durable Committed，再收尾 natives，最后清理事务收据。收据丢弃不会自动删除恢复证据。
- 同一个 canonical game_dir 的实例/旧路径入口使用同一运行 key、锁和账本。runtime 持有 Child 到退出；重开只能观察历史进程，不凭 PID 杀进程。
- 缓存 .lease 文件保留身份，由内核释放持有权；.lock 仅是诊断元数据。安装全程持共享使用租约，GC 持独占租约并逐 blob 持锁到删除结束。
- 账号索引有持久代次，写索引、发布凭据、移除和重开对账共用账号文件租约；刷新单飞管进程内网络请求，代次管跨入口迟到响应。短期令牌仅在内存按单调时钟续期，refresh credential 仅以 CurrentUser DPAPI 密文落盘。
- 关闭桌面取消在途认证，拒绝新的安装/启动请求并等待安装收尾（已经进入准备的启动尚未统一等待）；已运行游戏保持默认独立存活。

## 约束与热点

用源码 ARCH(...) 注释定位仍需小心的扩展点：

- INSTANCE-STORAGE：实例只读当前schema；列出、详情和操作准备共用无副作用的读取，不迁移格式或自动重命名目录。runtime只读`<game>/.ylmcl`这一份账本，不向祖先目录扫描历史记录。
- COMPAT-MERGE：原始库的持久保留与有效 classpath 替换是两个视图。新增 loader 覆盖前证明二者有效产物一致，不分别在壳补丁。
- JAVA-LEGACY：缺 javaVersion 的旧版本回退尚有历史前缀逻辑；新/奇怪版本需由 adapter 声明要求，不能不断扩张前缀表。
- RUNTIME-IDENTITY：历史记录仍以 PID 作保守存活观察；进程创建身份尚未持久化。增加重接/停止前必须补足，当前未知/复用会保守阻止重开，不误杀。
- DETACHED-LOG：监督期间 stdout/stderr 每秒检查 8 MiB 上限并做同长度秘密掩码，保留 8 个正常终态会话；公共日志读取另走脱敏投影。退出启动器后直接继承的文件不再有持续上限/过滤，若要求全时保证需常驻 owner，不能简单添加无界管道线程。
- INSTALL-PIPELINE：orchestrator 仍是较大的事务编排体；先提取内聚的阶段函数再增加布局分支，不另造第二套安装状态机。单纯按行数拆文件不等于降低耦合。

微软认证、加载器实际安装、Java 自动下载、全流程导入及服务端套件继续沿 ROADMAP；服务端依赖不加入客户端默认图。没有证据的全版本/多平台支持不对外宣称。

## 验证入口

docs/DEVELOPMENT.md 列命令；fixtures/README 解释 golden 来源，不能用 Rust 结果重生成并自证。独立 R22 报告是修复前快照；本轮 M1 集成记录说明其后变化与实机证据。自己的实施验证不自动升级成独立复核。

## AI 修改前速查

本轮资源接点：`resource_source`只翻译来源类别/文件/依赖；`resource_install`拥有收据、目标目录及受管操作；`install::file_download_config`统一资源与整合包的下载偏好。隔离/运行锁沿`instances/runtime`，不能在React补路径或依赖规则。CLI/Tauri同调AppService；世界列表是该用例的只读投影。人物`inventory`仅负责GUI坐标/投影，`scene`复用同一网格/GPU资源，不引入游戏业务。

完整跨模块接口索引见 [INTERFACES](INTERFACES.md)。源码 ARCH-BOUNDARY 标记各层的入口不变量，ARCH(...) 标记待维护热点。必要功能继续内建，内部职责独立。

一次改动必须回答：规则属于哪一层；谁持有状态/资源；是否复制规则或序列化；是否改变公开接口或持久schema。新增适配先走 VersionGraph/LoaderAdapter；IO走storage/download；顺序走orchestrator；业务用例走app；shell只适配。避免按页面建第二个业务服务或按功能重复注册中心。

审查边界时依次读取 contract→app门面→实现模块→CLI/Tauri→TS消费者；核对必需/可选字段、枚举和错误、取消/失败/重连，以及迁移/保留用户文件。修改公开契约须列出受影响消费者和验证，不把格式化/移动文件当作已降低耦合。
