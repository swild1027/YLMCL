# 本机游戏发现

## 入口和责任

玩家第一次打开游玩页时，只在已有的一次性引导标记允许时查常用目录。隔离预览不开自动查找。首页的「找回已有游戏」和游戏库的「找回游戏」打开同一块操作区。玩家可以重查常用位置、选一个文件夹或逐个勾选本机固定磁盘。取消选盘不创建任务，清空后不能开始。文件夹支持本机移动盘的实际路径。返回游戏库时查找继续，可以中途停止。

[共享服务](../../crates/ylmcl-app/src/version_service.rs)在后台读取，[原生视图](../../desktop-gpui/src/player/library/discovery.rs)订阅同一个任务的变化。第一次结果之前按短间隔合并通知，已有结果后降低更新频率。无新事件时不轮询。当前任务和最终结果在内存里保留到下一次查找或退出。旧版刷新命令、首次扫描标记、排除规则、任务复用、取消回执和旧字段保持兼容。原生入口使用独立的只读查找请求。排除和明确接入仍使用版本服务的既有写入口。结果中的目录及其版本库需要重验文件系统身份。

| 看到的结构 | 可以据此做什么 |
| --- | --- |
| `versions/<名>/<名>.json` 有客户端入口、继承或相符的版本字段 | 报告版本线索。实际接入时仍由版本池逐项核对，复用加载器和继承链识别。可接入不保证能启动。 |
| 有版本文件但缺客户端、声明与目录不符、部分损坏 | 保留需要核对的提示。只有残缺资料时不作为正常版本池接入。 |
| [Prism](https://github.com/PrismLauncher/PrismLauncher/blob/ca9f06ffbd768a261913b4b8791a84550c901584/launcher/minecraft/PackProfile.cpp) 与 [MultiMC](https://github.com/MultiMC/Launcher/blob/b56ab2ebed03c8e33ed8829b3fc1d24b8df332b5/launcher/InstanceCreationTask.cpp) | 同一实例的 `instance.cfg` 和 `mmc-pack.json` 需要同时存在。读取组件表里的游戏声明。常用位置参考[目录文档](https://prismlauncher.org/wiki/getting-started/data-location/)。 |
| CurseForge 与 [ATLauncher](https://github.com/ATLauncher/ATLauncher/blob/dfb68bc9abf8dec5519bf19b5febe9ab7b3a0964/src/main/java/com/atlauncher/managers/InstanceManager.java) | 前者用 [minecraftinstance.json 样例](https://github.com/bwz-kk/sklauncher-curseforge-guide)中的版本和加载器等附加线索，后者核对 `instance.json` 的版本、启动器和整合包字段。保留原启动器的管理方式。 |
| [Modrinth App](https://support.modrinth.com/en/articles/9977693-where-are-my-instances) | 区分[旧版 profile.json](https://github.com/modrinth/code/blob/79803eef022c420211b00ae4963432a72df56b91/packages/app-lib/src/state/legacy_converter.rs)和当前的 `app.db`、`profiles` 加实例游戏内容。只检查数据库文件名，无法从这些目录线索推断确切版本时不填版本号。 |
| 选项文件、存档目录与资源包或模组目录共同出现 | 作为游戏资料提示。链接或云端占位的版本目录单独说明，不自动穿过它。 |

默认不检查账号、存档内容、可执行文件和压缩包。识别器只读取与布局匹配的有限元数据，单份上限 4 MiB。专用启动器的新格式、拆散的目录、只剩一个世界、设置数据库和实例分别移走或只有归档文件时可能查不到。这里针对 Java 版。备份与开发产物可以和在玩的版本长得一样，路径线索只作提示，结果数不能等同于可玩实例数。

## 选型

- 阅读 Arke 的 [索引构建调度](https://github.com/Koimsurai/Arke/blob/bed81cd4256df94d73d3085cf91716669eec5ab2/crates/core/src/index/build.rs)、[Windows 目录枚举](https://github.com/Koimsurai/Arke/blob/bed81cd4256df94d73d3085cf91716669eec5ab2/crates/core/src/winfs.rs)、[卷级 MFT 读取](https://github.com/Koimsurai/Arke/blob/bed81cd4256df94d73d3085cf91716669eec5ab2/crates/indexd/src/mft.rs)及 [USN 日志](https://github.com/Koimsurai/Arke/blob/bed81cd4256df94d73d3085cf91716669eec5ab2/crates/indexd/src/usn.rs)。其索引适合反复搜索任意文件名，有寻道代价的盘和并行存储也分开调度。YLMCL 的高价值线索集中在极少数文件名和特定目录组合。本实现单独编写，未复制其 [AGPL 代码](https://github.com/Koimsurai/Arke/blob/bed81cd4256df94d73d3085cf91716669eec5ab2/LICENSE)，没有增加服务、卷级访问、系统权限或常驻索引。
- [识别与遍历](../../crates/ylmcl-app/src/version_pools/discovery.rs)先看高概率位置，再在选定范围用已有 Rayon 的任务专用线程池分摊工作。只在枚举已看见 `versions` 时进一步读取。待处理目录分给空闲线程，结束后释放线程池。保留结果与边界，去掉逐目录存储完整字符串的去重表。目录链接和重解析点不作为子树入口。
- 快速查找限高概率位置，最多检查 256 处。整盘遍历没有旧的十层上限，不再全局跳过名字是 assets、logs、Program Files 等的自定义位置。已接入和排除范围、已确认的 YLMCL 受管实例、系统目录、依赖缓存和可识别的工程夹具等会跳过。常用位置与全盘访问可能重叠，计数为访问次数。识别出游戏后略过它的资源、库和存档等内部目录。
- Rust 1.100.0 的 Windows 目录读取已采用基础信息枚举。本机按相同范围和八个线程另做候选实现对照。标准库 18.60 秒，直接 Win32 基础枚举 19.24 秒，[大缓冲读取](https://devblogs.microsoft.com/oldnewthing/20131024-00/?p=2843) 19.45 秒，[目录句柄](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_full_dir_info) 的 4 KiB 与 16 KiB 分别 19.16 和 19.07 秒，[NT 原生目录查询](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-ntquerydirectoryfile) 17.29 秒。每组为探索性单轮。最后一项的小幅优势尚不足以承担额外的平台接口、变长记录解析与兼容性维护，产品保留标准库路径。实验代码没有进入产品。

## 实测

两块 NVMe、三个固定盘符，Windows 普通用户，Rust 1.100.0 Release，旧版为 6K 的原始 `walk_root`。在已有系统缓存下交替运行两版，各三个新进程取中位。另在独立样本的两棵目录树分别放 6,400 个普通叶目录、1,600 个普通文件及五个标准游戏，改变运行顺序，各四轮取中位。首个结果按约 1 ms 间隔观察扫描器内存，不含创建窗口或 GPUI 刷新。计时从遍历入口开始。进程 CPU 取 GetProcessTimes，私有提交和工作集用 K32GetProcessMemoryInfo 约每 15 ms 采样。测试进程只跑一个测量用例。没有清系统缓存。

| 条件 | 旧遍历 | 新遍历，均衡 |
| --- | ---: | ---: |
| 三盘首个结果 | 5.348 秒 | 9.1 毫秒 |
| 三盘结束 | 42.24 秒 | 20.93 秒 |
| 三盘目录访问 | 210,234 | 496,199 |
| 三盘累计 CPU | 42.11 秒 | 162.95 秒 |
| 三盘私有提交峰值 | 30.96 MiB | 5.37 MiB |
| 三盘工作集峰值 | 38.60 MiB | 13.33 MiB |
| 两棵相同目录树，首个结果 | 37.6 毫秒 | 6.5 毫秒 |
| 相同目录树，结束 | 1.804 秒 | 0.283 秒 |
| 相同目录树，累计 CPU | 1.820 秒 | 2.102 秒 |
| 相同目录树，其他 I/O 操作计数 | 312,533 | 185,008 |

三盘旧版的 134 个位置都在新结果内。133 个有版本池证据，另一个的 versions 是重解析点，保留入口说明。另发现 25 个版本池、一个 Prism 布局和三处游戏资料。新遍历共 163 处，453 次访问无法读取。对照使用本地路径摘要，没有公开真实目录。相同目录树两版的十个目标完全一致。另用 NTFS 联接构造范围外诱饵，扫描只允许接入范围内的一处普通版本库。不能推断未授权位置或未知布局的召回率。

累计 CPU 包含多核并行，实际整盘访问显著增加，耗时下降的代价是更高的短期 CPU 使用。独立探索轮中 2、4、6、8、12 路查找分别为 39.34、27.81、22.20、18.60、15.68 秒。结合现有资源档位，节约、均衡、性能分别限 2、8、12 个工作线程，另受可用逻辑处理器数量限制。仅完整查找使用专用线程池。磁盘类型、文件数量、过滤驱动及当时负载会影响结果，未在机械硬盘、网络盘或其他机器验证。不把一次本机测量推广为固定速度承诺。

[测量入口](../../crates/ylmcl-app/src/version_pools/discovery/tests.rs)为显式忽略测试。只在获授权时设置 `YLMCL_BENCH_ROOTS` 为本机绝对路径列表，运行 `cargo test --release -p ylmcl-app --lib profile_version_walk -- --ignored --test-threads=1 --nocapture`。可选 `YLMCL_BENCH_THREADS` 控制测量并行度。路径摘要也只留在本机。测量入口直接遍历指定范围，不读取玩家排除偏好。日常查找应走产品入口。

[原生回放](../../scripts/gpui/game-discovery-replay.mjs)使用临时目录和启动器回环数据。实际操作选盘、清空、重新选择和取消。文件夹选择由夹具提供，后续遍历、筛选、版本登记和读回均走正常入口。没有自动提交真实磁盘搜索，也没有从测试文件启动游戏。

## 6M · 从 Prism 或 MultiMC 创建独立副本

选中识别出的实例后，可以直接「预览导入」。文件夹预览和 ZIP 导入共享 [Prism 解析器](../../crates/ylmcl-app/src/modpack/prism.rs)。先核对版本、加载器、补丁、运行中的世界和存储位置，再显示内容分类、文件数、世界、模组、来源大小、临时空间和可用容量。此阶段没有创建任务或打包。取消会通知后台读操作退出。

原实例的 `minecraft` 和 `.minecraft` 目录只能有一份。保留游戏内容，包括存档、模组、配置、资源包和截图。跳过日志、崩溃报告、运行锁、原生库临时目录和已知的启动器账号文件。启动器外部命令不会执行。启用了依赖外部命令的启动流程、遇到链接、无法核实的组件、隔离布局冲突或容量不足时，界面说明原因并停止提交。游戏内的第三方模组和脚本可能带有自己的本地数据，后续运行游戏前仍需确认来源。此副本不是用于公开分发的分享包。

[副本实现](../../crates/ylmcl-app/src/modpack/independent.rs)使用 SHA-256 绑定目录身份、目标位置及选中文件的路径、长度和实际内容。核对字节在显式预览时才发生。确认后进入 [下载任务](../../crates/ylmcl-app/src/tasks.rs)，以未压缩的临时 ZIP 复用现有提取、来源记录、安装候选和发布逻辑。核对复制流和预览的摘要，改变后拒绝旧确认。首次准备阶段支持暂停、取消，完成后只保留副本和必要回执，不保留一份用于修复的原包。任务重试沿用确认依据，已完成准备的任务可沿用原发布回执。

临时文件在目标磁盘上，句柄关闭后释放。峰值空间约为用户内容加一份临时容器，文件系统分配、元数据和后续安装游戏、加载器、Java 所需空间另计。当前导入沿用整合包 16 GiB 提取上限和迁出工具的 250,000 项目录规模预算。特大型世界应先独立迁出。对没有遵守存档锁的第三方程序，不能证明正在写入中的世界具备一致性，建议先退出游戏。

[独立性用例](../../crates/ylmcl-app/src/modpack/independent/tests.rs)验证改动副本不影响原件、同长度源内容变化、重开后重试、替换存储位置、外部命令、运行锁、两个游戏目录冲突及取消。导出副本的七个玩家文件后将两份资料移到不可用位置，分别用标准 ZIP 读取器和 Windows 系统 tar 解压，逐项比较内容。另用 64 MiB 文件在真实写入进度出现后暂停、核对两次进度不变、取消，确认原件仍在且没有登记实例或留下临时包。用例使用隔离资料，未运行游戏。

[原生交互回放](../../scripts/gpui/prism-copy-replay.mjs)覆盖不兼容提示、展开文件范围、取消、改名、提交、回执和返回游戏库。只有确认操作产生一份副本，任务网络传输为零。回执明确为导入完成，游戏库仍提供后续安装。
