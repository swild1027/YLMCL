# 封闭内测 HF3 · 整合包导入和安装

## 为什么还在等

一份 Minecraft 1.20.1、Forge 47.4.20 的本地整合包，成功任务记录跨 322.322 秒。按文件时间和日志边界复核，导入到登记整合包资料约 19 秒。两个线索对调度设计有用。

- 声音、材质等按内容标识的文件已有提前下载路径。3,510 个资源对象在第一个安装步骤的日志写完前已进入缓存。应用直到后续核对游戏文件时才显示数量。旧任务的阶段顺序不等于发出请求的顺序。
- 当资源索引需要下载时，这条提前下载路径没有同时处理普通运行库。最后一个处理器写完日志后才出现 76 个运行库文件及 1 个游戏缓存文件。安装器准备 36 个依赖时还逐个等待，之后才取客户端 JAR。客户程序进缓存和最后一个工具进缓存之间间隔约 118 秒。期间还有 Java 准备等工作，不能把这段时间全部归到网络或调度。

没有对玩家实例做修改。观察窗口仅涵盖这一次安装，文件时间不能用来推算实时带宽或每个请求的耗时。

## 安装及取消边界

- [安装输入](../../crates/ylmcl-app/src/installer/inputs.rs)把客户端放在首位，文件并发上限取用户窗口与 16 的较小值。它和运行库、索引、资源对象使用同一个下载管理器，继续受实际站点容量、限速、冷却和取消约束。工具路径可能交叠时回到声明顺序。嵌入的 JAR 每次只展开一份。任一输入失败会停止新增工作，并等已进入的同批请求退出。
- [提前准备](../../crates/ylmcl-orchestrator/src/prefetch/loader.rs)排除安装器自己准备的文件和本机已有来源。对有已知摘要的运行库、原生库和日志配置滚动补位，与资源索引和资源对象共享有界并发。优先保留索引位置。预取只写缓存，交给正式安装时复用同一批结果。缺少校验信息、需要处理器生成或要等路径检查的文件仍在正式流程处理。
- [处理器运行](../../crates/ylmcl-orchestrator/src/installer_run.rs)维持 Forge 声明顺序。在 Windows 使用 [CREATE_NO_WINDOW](https://learn.microsoft.com/en-us/windows/win32/procthread/process-creation-flags)，继续收集标准输出、错误和超时信息。6 个独立见证进程用 [GetConsoleWindow](https://learn.microsoft.com/en-us/windows/console/getconsolewindow) 和 [IsWindowVisible](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-iswindowvisible) 核对自身控制台可见性。这只约束启动器直接创建的进程。
- [任务控制](../../crates/ylmcl-app/src/job.rs)在同一把锁内决定是否接受暂停或开始运行处理器。准备时可暂停，执行处理器及最终提交期间不接受暂停。暂停时也可取消。主动取消清除本任务的临时资料、记录和没有其它使用者的新缓存。已有缓存、共享文件、玩家手改文件仍按原有归属保护。
- [阶段进度](../../crates/ylmcl-app/src/tasks/progress.rs)分开显示提前缓存、正式核对和就绪。客户端按自身字节进度显示。提前缓存结束时保留实际数量，没完成的工作由后续安装接手。处理器输出在进入事务前发出对应的开始事件，完成时按 ID 回填角色。旧回执只有在安装、提交、全局文件计数均完成且无失败和在途条目时，才在读取视图中校正能互相印证的游戏主程序和运行库等待状态。

## 本机对照

Windows x64，同一机器，均在独立目录内。基线为存档改造后的 `53f2e57`。使用 [原生安装回放](../../scripts/gpui/installer-flow-replay.mjs)，两边使用同一份回放夹具、相同 JDK 17 和固定延迟的 127.0.0.1 HTTP 服务。每次冷缓存，顺序 ABBAAB。读任务创建和终态时间，比较已校验缓存文件落盘与最后一次处理器日志时间。

| 原生回放 | 三次总耗时（秒） | 中位数（秒） | 第六步结束前已缓存的 77 个运行文件 |
|---|---|---:|---:|
| 基线 | 12.701、12.933、13.032 | 12.933 | 0 |
| HF3 | 7.295、7.435、7.785 | 7.435 | 77 |

任务耗时中位数缩短 42.5%。两版均含 36 个工具、256 个资源对象、320 个覆盖文件、真实 Java 进程运行的 6 个合成步骤。基线最终显示客户端 0/1 和运行库 77/113，新版显示 1/1 和 113/113。游戏未启动。回环试验只验证调度和接线，不能用来预测公网下载或实际 Forge 处理时间。另测暂停后继续、暂停后取消，各自检查任务和文件终态。

[解压](../../crates/ylmcl-orchestrator/src/zip/pack/parallel.rs)复用校验过的打开句柄和中央目录，以独立读位置取流。只串行化对同一文件的定位与读取，解压、CRC、内容摘要和独立写入可同时进行。上限 4 个工作线程，各自复用 128 KiB 输出缓冲。目录、重映射、可能相互覆盖的条目和需要原始句柄检查的模组保留顺序。失败只撤销本次私有暂存。实现采用锁定的 [zip 9.5.0 读取接口](https://docs.rs/zip/9.5.0/zip/read/struct.ZipFileEntry.html#method.with_reader)。

用 [导入对照](../../scripts/measure-materialized-import.ps1) 驱动 release CLI，ABBA 各两次。计入指纹、解压、资料核对及登记，不含下载基础游戏、运行 Forge 或启动。每轮观察进程退出计数和耗时，抽取末次新旧文件树逐路径检查 SHA-256 和文件链接数。GTNH 的基线仅加入相同的旧版依赖识别规则，否则旧程序无法进入解压。

| 原包 | 样本耗时（基线 → 新版，秒） | 中位耗时 | CPU 总用时中值 | 峰值工作集中值 | 相同普通文件 |
|---|---|---|---|---|---:|
| 1.20.1 Forge 本地包 | 17.130、16.879 → 10.657、10.655 | 17.00 → 10.66 秒 | 16.50 → 22.59 秒 | 33.12 → 36.59 MiB | 10,192 |
| GTNH 2.8.4 Prism | 11.286、10.162 → 7.618、8.255 | 10.72 → 7.94 秒 | 16.39 → 15.23 秒 | 47.37 → 49.33 MiB | 11,969 |

两包耗时分别减少 37.3% 和 26.0%。第一包以额外 CPU 和约 3.5 MiB 工作集换取更短等待。单独探测 1、3、4、6、8、10 路时，4 与 8 路总耗时分别约 10.48 和 10.37 秒，CPU 总用时分别约 21.48 和 24.97 秒。小样本只能指导此处默认取舍，未测机械硬盘。

## 旧 Prism 依赖的依据

[兼容记录](../../crates/ylmcl-app/src/modpack/prism/legacy_forge.rs)只补全 Minecraft 1.7.10 官方客户端、Forge 10.13.4.1614、对应完整替换配置及可信仓库的精确坐标。适用于满足相同条件的 Prism ZIP 或本机目录，不看整合包名称。已有完整下载说明的条目沿用原检查。未知仓库、异常字段、不同版本和没有依据的裸坐标不会得到补全。

1. 用 [Mojang 版本索引](https://piston-meta.mojang.com/mc/game/version_manifest_v2.json) 核实 [1.7.10 版本文档](https://piston-meta.mojang.com/v1/packages/ed5d8789ed29872ea2ef1c348302b0c55e3f3468/1.7.10.json) 的 SHA-1 和客户端身份。安装计划仍核对所选基础游戏。
2. 用 [Forge 1.7.10 发行页](https://files.minecraftforge.net/net/minecraftforge/forge/index_1.7.10.html) 核对 1614 安装包（`fccafccf8ad4ce6d9f008e786b48ff53172bf9de`）和 universal（`25fd97f72beca728112256938e03e8105b1b78cc`）。对照 [Prism 组件记录](https://meta.prismlauncher.org/v1/net.minecraftforge/10.13.4.1614.json) 和已验证安装包内的 versionInfo。直接取得的 universal 与内嵌 JAR 逐字节一致。九份工具库使用清单声明的首个 JAR 摘要。
3. 其余两份 Scala continuations 库核对 Forge Maven 与 Maven Central 的校验文件。LZMA 和 Guava 核对 Mojang 官方库的 [LZMA 摘要](https://libraries.minecraft.net/lzma/lzma/0.0.1/lzma-0.0.1.jar.sha1) 和 [Guava 摘要](https://libraries.minecraft.net/com/google/guava/guava/17.0/guava-17.0.jar.sha1)，Guava 另对照 Maven Central。14 份都逐件直连取得并核对实物，总计 33,447,801 字节。一次 Scala reflect 直连超时后从同一官方地址重试成功。未向包内加入任何发行 JAR。
4. GTNH 2.8.4 原 ZIP 的独立副本完成导入。安装使用官方版本源，游戏主程序、资源和其余运行库从本机已有文件按版本清单校验后预置到隔离缓存。安装回执含 686 个逻辑资源，复核已发布材料 734 项全部匹配。再次安装新增 0 文件，物料下载 0 字节，额外放入的存档和配置样本未变。没有运行整合包的模组，尚未验证进入世界。

维护这些记录时应重新检查上游来源、完整坐标、下载文件长度和摘要。它们只标识文件，不能证明第三方代码安全。
