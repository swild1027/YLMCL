# 3A 第一轮：让可执行文件先工作，保留原有发布规则

复核基线 `62f5817`（相对第二阶段 `84a7ce9` 只有产品定位文档），Windows x64，Rust 1.100.0。这里的“首件暂存”指实际安装事务发出首个 `FileStaged`，不是首字节、可启动、整个安装完成或画面帧。

## 为什么原来会等

- [单文件选源](../../crates/ylmcl-download/src/manager.rs)：原来在得到首批可用来源后就只遍历那批。现在在可切换的决策点从原获准列表重新排序，按原始索引保留每个来源的尝试次数、校验重试和局部期限。比较的是仍有次数的来源，且同时尊重源站和重定向限制。原本允许的同源短退避重试仍保留，不额外发探测请求。
- [多文件调度](../../crates/ylmcl-orchestrator/src/lib.rs)：过去有界并发流把冷却睡眠也算成一个准备中的文件。现在先试已安装的有效材料、CAS、完整断点等；还没发起实际网络尝试、所有合法来源都在冷却且预算允许等待时，归还文件槽。只为该项留下[清单索引、期限、扣减后的预算](../../crates/ylmcl-download/src/file_work.rs)。到期先于新文件重新准入，全冷却时等最早期限或取消，不空转。没有把已经开始的 HTTP、范围补全或普通错误退避重新排成新请求。
- [预取](../../crates/ylmcl-orchestrator/src/prefetch.rs)移交同一种等待结果；直接用于解析的元数据仍由原调用等待。暂存仍为单消费者、容量 1 的交接队列；先后完成不改变目标归属、覆盖或提交规则。[整合包导入](../../crates/ylmcl-app/src/modpack.rs)与[服主 Modrinth 建服](../../crates/ylmcl-server-suite/src/modpacks.rs)复用[独立目标的批执行入口](../../crates/ylmcl-download/src/file_batch.rs)，保留原窗口和来源限制，建服仍为 6。组件归档仍按尺寸和顺序管理，不在此批中重排。没有新常驻工作线程或全局调度器。
- 设计参照：[libcurl 联合等待活动和最近期限](https://curl.se/libcurl/c/curl_multi_poll.html)、[Tokio 延期队列](https://docs.rs/tokio-util/latest/tokio_util/time/delay_queue/struct.DelayQueue.html)。这里只需对当前有限清单按到期时间取出索引，用标准库小顶堆即可。等待项数最多为该批清单长度，不声称任意大清单只用常数空间。

## Windows 对照

### 同一文件

[下载器实际入口](../../crates/ylmcl-download/tests/support/source_reselection.rs)，双源 HTTP 回环。A 传输时 B 从冷却恢复，A 交付错误正文、仅有一次尝试：旧版 A/B 各 1/0 请求、1,015 ms 失败且未发布；新版本 1/1 请求、1,019 ms 通过目标摘要并发布。收益是避免失败。A 要等 60 s、B 约 400 ms 后恢复、任务允许等待 850 ms 时，只向两者各请求一次并成功；A 已耗尽两次且 B 返回 404 的另一个用例为 2/1，无文件发布。

### 不同文件

原版安装入口、两个回环来源、12 份不同的 4 KiB 正文、外层和 HTTP 窗口均为 4，每个来源最多一次，无预取和自适应干扰。前 4 项来自 A（预置 1 s 冷却），后 8 项来自 B。B 快组立即响应，慢组每次正文延迟 400 ms。Release 两版交错三对，指标分别取中位数，单位 ms。计时仅覆盖安装，不含夹具构造和事后逐文件校验。

| 情形 | B 首请求 前→后 | 首件暂存 前→后 | 整次安装返回 前→后 |
| --- | ---: | ---: | ---: |
| B 快 | 1021 → 19 | 1017 → 28 | 1119 → 1090 |
| B 慢 | 1026 → 21 | 1023 → 436 | 1930 → 1098 |
| 全部来自冷却的 A | — | 1025 → 1020 | 1125 → 1114 |
| 无冷却、A/B 交错 | 18 → 20 | 26 → 27 | 124 → 129 |
| 12 个 CAS 命中，A 冷却 | 无 HTTP | 22 → 20 | 116 → 116 |

慢组在 150 ms 时的空闲 HTTP 许可从 4 变为 0，A 的首次请求仍在 1 s 以后。正常完成的冷下载各 12 次，无探测、无额外重试；暖组无请求。每项核对最终正文、提交标志、事务清理。150 ms 发起取消，前后约 159/172 ms 返回（从任务起点计），新版允许 B 已开始 4 个请求，但两边均无正式目标、提交标志和残留事务。另有[启用预取后暂存即取消](../../crates/ylmcl-orchestrator/tests/support/window_fairness.rs)的覆盖。**B 快时并没有获得一秒整体提速**；B 慢组节省的是可以重叠的等待时间。

- 慢暂存单独使用仓外测试副本：两版均只在异步暂存入口增加 65 ms 等待，48 项、各两轮。A 冷却时 B 首请求 1013–1167 → 65–76 ms，整次 5153–5259 → 4366–4854 ms。每次暂存事件取样的“已到服务端请求数减此前暂存数”两版最大均为 6，包含在途请求，非内存或磁盘队列字节。未用会强制串行的 between_files_delay；这一项不是真实低速磁盘测量。
- Minecraft 1.7.10 真实资源索引及 674 个校验过的不同对象（686 个逻辑名），回环重放，测试客户端及一个库为夹具；每版独立根一轮，空缓存均 677 次请求、112,293,332 字节；再次安装均 0 请求、0 网络字节。前/后空缓存安装 3954/3831 ms、暖缓存 4067/4229 ms。默认测试配置未启用目标跳过，暖缓存仍有校验和暂存，不能把零下载说成零写入，也不能从这组样本断言大整包更快。
- 另按 250 ms 间隔对真实清单的测试进程采样，每版两轮、每轮 51–54 个样本。私有提交采样峰值约 116.6–118.5 → 116.2–121.2 MiB，CPU 累计约 18.8–20.7 → 19.1–19.2 核秒。包含进程内回环服务、驻留夹具、冷暖两次运行及事后校验；单独采集，不计入上表。采样器另耗约 0.33–0.94 核秒。没有稳定的内存或 CPU 下降结论；不外推到真实公网、设备物理 I/O 或整机常驻。
- [真实导入入口](../../crates/ylmcl-app/tests/pack_import_wait.rs)用 mrpack 的 429 建立冷却，再导入 7 项 ATLauncher。Debug 回环、相对首次 429 请求，健康项 2022 → 106 ms；两版整段约 2.1 s，正常发布内容一致，取消时未发布。服主[独立回归](../../crates/ylmcl-server-suite/src/modpacks_wait_tests.rs)覆盖授权过滤、客户端专属文件排除和缓存命中，不把它计为公网建服测速。

## 进度、终态与复现

[任务记录](../../crates/ylmcl-app/src/tasks.rs)区分接收字节与阶段完成；[桌面](../../desktop-gpui/src/transfers/progress.rs)用同一组名称显示当前阶段和明细，无有效总量不推断百分比。实际 GPUI 回放从“导入并安装”进入，使用 5200 个覆盖文件和两个回环来源文件，验证解压、暂停、继续、首件 1/2、取消及未完成。尚未公开和已清理的候选不提供无效的首页入口；保留已发布的实例。另验证损坏的测试包显示“核对整合包 · 未完成”。技术日志仍保留错误依据。

- 定向用例：`cargo test --locked -p ylmcl-download --test download source_reselection`、`cargo test --locked -p ylmcl-orchestrator --test install_orchestrator window_fairness`、`cargo test --locked -p ylmcl-app --test pack_import_wait`。
- [手动回环测量](../../crates/ylmcl-orchestrator/tests/support/execution_probe.rs)：设置 `EXECUTION_CASE` 为 `fast`、`slow`、`all`、`mixed`、`warm` 或 `cancel`，执行 `cargo test --release --locked -p ylmcl-orchestrator --test install_orchestrator -- --ignored --exact execution_probe::measure_stage3_execution --nocapture`。真实索引将 `YLMCL_REPLAY_ASSET_INDEX` 指向隔离的 `assets/indexes/1.7.10.json`，将测试名换成 `execution_probe::real_vanilla_manifest`；对象由同级资产根只读提供。不要将夹具、玩家资料或机器日志提交至仓库。
