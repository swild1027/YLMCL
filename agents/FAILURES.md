# 已证实失败事实日志

这份日志只收录有明确条件和证据的缺陷、失败实验、错误推断。**不收录成功配方、最佳实践或永久最优值**；记录中某方法失败，不等于换条件后仍失败。新方案可以复测；结论必须保留负载、环境和边界。已修只指注明的候选，不代表main已接收。

截至2026-11-15，历史证据来源基线为`a4e01d7709895e5868784391d2e02eb6962bb8c0`。下列路径/行号指归档时原文，下述候选证据的摘要见[manifest](../docs/archive/README.md#history-0eae60967b)。历史文中成功方法和旧指令不是本日志的现行规则。

## F01 · 把Low产物当普通桌面产物

- 条件/事实：本机开发目录和exe继承Low标签，实际子进程RID4096，覆盖层IPC返回错误5，进入`GPP64+0x9abb6`空指针链。
- 已否定：父PowerShell为Medium或IsTokenRestricted=false就能证明子进程为Medium；换父启动器/资源管理器能消除exe文件标签。
- 边界：本机该产物条件；不是所有正常发行环境的普遍故障。已查明，2026-11-15又因漏读历史重复发生。
- 证据：[宿主记录](../docs/archive/README.md#history-5e8dec9d52)原62–70行；[Java记录](../docs/archive/README.md#history-438ef514b4)原111行。

## F02 · 将异常重入后的栈溢出误认作Rust业务递归

- 条件/事实：首个异常为GPP64空指针访问冲突，后续异常分发/临界区路径重入才出现栈溢出；已有8MiB栈仍失败。
- 已否定：仅凭末尾stack overflow就归因Rust业务递归，继续增栈能修好首个异常。
- 边界：该故障链；不能归因所有其它栈溢出。
- 证据：[宿主记录](../docs/archive/README.md#history-5e8dec9d52)原13–17行。

## F03 · GPU、框架、语言替换未消除同一故障

- 条件/事实：disable-gpu仍失败；去掉Tauri和业务的Rust Win32窗口、ANSI/Unicode、提前STA/GDI+、更换exe名称、纯C窗口仍复现。
- 已否定：Tauri/WebView2/React/Rust运行时是该崩溃的必要触发条件；这些替换足以修复该问题。
- 边界：这些具体对照无效，不永久禁止GPU参数或其它技术选择。
- 证据：[宿主记录](../docs/archive/README.md#history-5e8dec9d52)原15、62行。

## F04 · 构建覆盖错误5后继续验旧exe

- 条件/事实：链接生成deps下新exe，但覆盖默认输出因占用错误5失败，默认路径仍可能是旧字节。
- 已否定：整条构建可以记为成功，或运行默认路径就等于验证本次源码。
- 边界：产物身份/构建结果问题，不是新源码的业务失败结论。
- 证据：[宿主记录](../docs/archive/README.md#history-5e8dec9d52)原35、52行；[Java记录](../docs/archive/README.md#history-438ef514b4)有本轮重新区分产物的证据索引。

## F05 · Java暂存嵌套使可用最终路径也安装失败

- 条件/事实：原JVM暂存探测路径263字符，发布后路径244字符；真实JVM在暂存阶段无法正常启动。
- 已否定：暂存层级不影响JVM探测，或最终路径足够短就保证安装阶段可启动。
- 边界：Java候选已修并实测；不能将所有Windows拒绝访问或error3/5归为长路径。
- 证据：[Java记录](../docs/archive/README.md#history-438ef514b4)原116行；本机`target/java-staging-path-evidence.json`。

## F06 · 旧清单响应覆盖较新操作

- 条件/事实：list先发出，扫描/卸载完成后旧list才返回，会把旧行写回UI；目录查询保护不覆盖清单请求。
- 已否定：只防目录查询过期响应就覆盖所有Java页面竞态。
- 边界：候选已修，迟到响应有浏览器回归。
- 证据：[Java记录](../docs/archive/README.md#history-438ef514b4)原117行；`frontend/tests/native-java.browser.mjs`。

## F07 · Windows路径前缀变化漏掉受管身份

- 条件/事实：文件存在时canonicalize带verbatim前缀；删除后失败回退成另一形式，旧路径可能被误当外部路径而绕过租约预期拒绝。
- 已否定：存在与不存在路径可以直接按这两种字符串形式比较身份。
- 边界：Java候选已修，删除后再申请租约有行为回归。
- 证据：[Java记录](../docs/archive/README.md#history-438ef514b4)原117行；`crates/ylmcl-app/src/java_tests.rs`。

## F08 · 能保存设置不等于已有消费者

- 条件/事实：候选`64952ef`的window_title/custom_info能保存读回，但真实窗口仍默认值、进程命令行没有消费者。
- 已否定：contract/CLI/持久化测试及构建通过，足以证明设置在实际游戏生效。
- 边界：该候选被退回，后续`2635c6d`已修；不是当前仍待派工缺陷。
- 证据：[本机版本验收](../docs/archive/README.md#history-2892e4cb5b)原49–64行。

## F09 · 低信号门槛让已开始的并发试探无法结束

- 条件/事实：初版`3d1ec53`在来源总限速下升至32，单窗常为7件/56KiB，低于启动门槛，评估阶段不结束；该网络结果被否决。
- 已否定：将试探启动门槛持续用于已开始评估的退出判断。
- 边界：OPT2候选已修，不重派为当前下载引擎待办。
- 证据：[下载引擎验证](../docs/archive/README.md#history-1498229b71)原26、31、65–67行。

## F10 · 更多哈希线程在该负载下反而更慢

- 条件/事实：同一暖页缓存文件集合、20次轮换内核测量，4路P50为84.549ms，8路为96.609ms且CPU更多。
- 已否定：增加到8路在这组实现/负载中是改进；线程更多必然更快。
- 边界：不固化4路为最优，不凭该组指定慢的内部原因。
- 证据：[下载引擎验证](../docs/archive/README.md#history-1498229b71)原125–138行。

## F11 · 复制中顺便校验未必减少总耗时

- 条件/事实：Windows热页缓存的真实事务暂存对照，16MiB流式复制同时校验P50为40.88ms，原路径30.00ms，回退约36.3%；小文件方向不同。
- 已否定：减少一次显式读取就必然更快。
- 边界：原型未接收；不将回退单独归因SHA-1或物理盘。
- 证据：[下载引擎验证](../docs/archive/README.md#history-1498229b71)原367–376行。

## F12 · 只看P95下降掩盖P50回退

- 条件/事实：8MiB回环原型中，64KiB缓冲/流中SHA-1的P95降低，P50却从46.49ms回退到58.68/52.77ms。
- 已否定：仅凭P95改善即可宣称下载体优化有净收益。
- 边界：该原型未接生产，不证明缓冲或流中校验永远无效。
- 证据：[下载引擎验证](../docs/archive/README.md#history-1498229b71)原380–391行。

## F13 · 来源总限速下增加Range分片反而回退

- 条件/事实：相同共享总速率下，单流P50/P95为341.29/346.94ms；2片356.13/371.78，4片351.55/366.03。
- 已否定：每连接独立限速场景的分片收益可外推到来源总限速。
- 边界：简化HTTP/1.1原型，未测H2，生产未启用该原型路径。
- 证据：[下载引擎验证](../docs/archive/README.md#history-1498229b71)原380–391行。

## F14 · 内核倍率被误写成完整安装倍率

- 条件/事实：194→85ms只测独立哈希内核，未替换整个build_inventory；混合阶段约955ms，完整安装约1.6s。
- 已否定：据独立内核结果宣称安装快2.3倍；或将另一轮每场景仅三对的简测外推为可靠P95、统计显著性或长期回归保证。
- 边界：统计口径错误，不新增性能缺陷；不将旧测量绑定到新HEAD。
- 证据：[下载引擎验证](../docs/archive/README.md#history-1498229b71)原15、123–138行。

## F15 · 零文件替换不等于没有事务提交

- 条件/事实：已有目标样本installed=0、skipped=1028、network=0，仍执行真实事务和提交标记。
- 已否定：从零替换/零网络推断没有事务提交。
- 边界：被明确否决的解释，不是现行缺陷。
- 证据：[下载引擎验证](../docs/archive/README.md#history-1498229b71)原50、84行。

## F16 · 旧清理器把整个自定义target当缓存

- 条件/事实：旧workspace-hygiene的apply选中整个自定义Cargo根及整个原生target；受控临时夹具中，根内邻接的模拟evidence.txt被一并删除。
- 已否定：有Cargo标记就能递归删除整根，或旧单测通过就证明邻接验收材料会保留。
- 边界：本轮已修工具并增加邻接证据保留回归；反例使用合成文件，没有删除真实用户数据。不能由此认定其它所有清理器有同一缺陷。
- 证据：[旧清理器](../docs/archive/README.md#history-eae3c71fb5)；本机`target/hygiene-negative-evidence.json`；`scripts/workspace-hygiene.test.mjs`。

## F17 · 候选差异路径不能原样用于主仓的 git add

- 条件/事实：治理变更在候选树移除了其独有的旧文档，主仓从未跟踪这些路径。主仓部分删除已暂存后，重试仍从 HEAD 枚举待暂存路径。两种情况都使批量 git add 报 pathspec did not match any files。
- 已否定：把候选的完整差异路径，或把包含已暂存删除的 HEAD 差异，直接当作主仓当前可暂存清单。
- 边界：本轮主仓切换的实际失败，涉及 Git 索引与工作树的当前状态。
- 证据：候选治理提交 `ca20b6c`、主仓切换前提交 `a885ce6`，以及本轮两次主仓暂存命令的失败输出。

## F18 · 手动重新扫描漏掉官方启动器运行时

- 条件/事实：Windows 用户没有通过 `PATH` 或 `JAVA_HOME` 暴露 Java，三套 x64 JVM 位于 `%APPDATA%/.minecraft/runtime/<组件>/bin/java.exe`。现有候选扫描只读环境变量及有限的安装目录，未枚举这个根。直接运行三个 JVM 的 `-XshowSettings:properties -version` 均退出 0。
- 已否定：将此环境下的扫描空结果解释为本机没有 Java，或用再次扫描补齐未枚举的来源。
- 边界：候选 `11f942a` 已在 Medium 原生窗口扫描到本机三套 Java；其它安装方式的覆盖率仍须实测。
- 证据：候选 `ca20b6c` 的 `crates/ylmcl-app/src/java.rs` 中 `discover` 和 `scan_roots`；本机探测返回 `17.0.8+7-LTS`、`21.0.7+6-LTS`、`25.0.1+8-LTS`，架构均为 `amd64`。

## F19 · 用隐藏控制台的启动验收覆盖双击场景

- 条件/事实：把带 `custom-protocol` 的 debug 内嵌构建交给用户直接打开，旧的 Windows 子系统属性只随 release 生效。上次自动验收使用 `windowsHide`，没有暴露控制台。用户双击后出现空终端，关闭终端也关闭启动器。旧可执行文件 PE Subsystem 为 3（Windows CUI）。
- 已否定：内嵌资源、能脱离 Vite、Medium 权限或隐藏方式启动成功足以证明双击时无控制台。
- 边界：候选 `2b0d1b4` 经普通启动检查，PE Subsystem 为 2（Windows GUI），原生界面运行中 `AttachConsole` 返回错误 6，退出码 0。
- 证据：旧 SHA256 `0117d403c08ef718b9888fb185ffea975066beb87ec80db02ce39b6fbda7e5d6`；新旧对照记录 `%LOCALAPPDATA%/YLMCL/jx/panel-aJs1hM/acceptance.json`。

## F20 · 向玩家直接显示网络请求异常

- 条件/事实：旧版 Java 下载目录遇到 DNS 解析失败，将嵌套 HTTP 请求异常、URL 和 Winsock 11001 原样显示在主提示中。用户处于断网场景，无法从界面判断原因。
- 已否定：原样显示底层异常链足以让玩家判断无法联网及恢复操作。DNS 失败本身也不足以证明设备已断开网络。
- 边界：候选 `0b5b028` 已验证浏览器离线分支、DNS 分支和原生受控请求失败。平台指示离线及服务不可达分别说明。
- 证据：`2b0d1b4` 的 `frontend/src/lib/gateway.ts`；用户 2026-11-16 的报错截图；`frontend/tests/native-java.browser.mjs` 和原生 `%LOCALAPPDATA%/YLMCL/jx/offline-help-LrHGbb/acceptance.json`。

## F21 · 固定磁盘深度扫描到达自定义游戏目录但漏登记

- 条件/事实：子目录在递归前进入 `visited_keys`，确认其为游戏根后再次插入才允许登记。隔离夹具从父目录遍历三个目录，发现零个，直接以相同游戏根进入时发现一个。
- 已否定：访问到目标目录或扫描顺利结束，足以证明已发现该目录中的有效版本。
- 边界：`43619ec` 和 `0b5b028` 的深度递归路径。已知根的独立检查仍可发现。
- 证据：[全仓审查 A1](../docs/archive/README.md#history-6d4a52f557)；`%LOCALAPPDATA%/YLMCL/jx/review-ca42f49c/deep-scan.json`。

## F22 · 本地 Mod 覆盖复制失败后原文件消失

候选 `0b5b028` 的原生窗口使用合成 JAR。将实例自己的 Mod 文件选为覆盖来源，复制返回错误，原文件消失。两棵树的实现都先删除目标，再尝试暂存来源。工件和输入边界见[审查 B14](../docs/archive/README.md#history-6d4a52f557)及 `%LOCALAPPDATA%/YLMCL/jx/review-full-9876c28d/ownership-desktop.json`。

## F23 · 添加已托管的目录重复登记游戏根

候选 `0b5b028` 的原生窗口使用隔离实例。添加已登记的托管游戏根时分类仍为 `managed`，实例数从 1 增至 2，两条记录指向同一个游戏根。两棵树的手动添加都使用同一登记分支。证据见[审查 B15](../docs/archive/README.md#history-6d4a52f557)及 `%LOCALAPPDATA%/YLMCL/jx/review-full-9876c28d/ownership-desktop.json`。

## F24 · 安装恢复清理仍可使用的旧文件备份

用主仓 `0e192e6` 和候选 `0b5b028` 的实际 storage crate 分别运行隔离夹具。未提交事务的应用标记完整时回滚 1 个文件并恢复原内容。标记缺失或截断时回滚 0 个文件，保留新内容并清理旧备份。证据和重放范围见[审查 B17](../docs/archive/README.md#history-6d4a52f557)。

## F25 · 设置写请求省略载荷会覆盖已有配置

候选 `0b5b028` 原生隔离夹具先保存固定并发 3 和测试选项。给 `set_launcher_settings` 提交空请求后，固定并发回落为 `guarded`，选项复位。只带实例 ID 的 `set_version_settings` 同样清空覆盖。两树都有省略载荷的默认化。证据见[审查 C2](../docs/archive/README.md#history-6d4a52f557)。

## F26 · 同一实例的两套设置接受并显示不同的内存值

候选 `0b5b028` 原生隔离夹具对同一实例写入 3072 MiB 的实例配置和 6144 MiB 的版本设置。实例接口返回 3072 MiB，启动配置预览读取 6144 MiB。版本接口接受 65537 MiB，实例接口拒绝。这次夹具验证的是保存、读取和预览，涉及两个文档的读取优先级。证据见[审查 C6](../docs/archive/README.md#history-6d4a52f557)。

## F27 · 保存并发设置会改变在途任务的来源上限

候选 `0b5b028` 原生隔离夹具维持两个回环来源的下载请求，固定并发从 3 保存为 1。两个任务保持原执行 ID 和运行状态，来源上限均变为 1。界面和安装快照曾承诺更改只影响之后的任务。证据见[审查 C10](../docs/archive/README.md#history-6d4a52f557)。

## F28 · 默认启动路径的配置错误导致静默退出

`985ebd3` 的界面工件在隔离目录通过原生验收。本机默认 `%APPDATA%/YLMCL-rust/launcher.json` 是早期开发生成的文件，缺少现行格式要求的 `settings`。用 Windows ShellExecute 无参数打开同一工件，进程未显示窗口并以 101 退出。重定向输出证实，Tauri 2.12.5 在 `setup` 回调返回该配置错误时触发 panic，主入口的错误窗口未执行。

旧工件 SHA-256 `e8c43483b6e665ce5872387c20681d1525bfaa4df8d084f6bb3a8a6d4c7723ca`。证据见 `<workspace>-ui-polish-2026-11-17/shell-open-a.json` 和同目录的 `shell-open-panic.json`。复测 `direct-open/acceptance.json` 记录了隔离坏样本的错误窗口、退出码 1 和原样本哈希，以及本机默认路径恢复后的正常启动。故障范围是坏配置的初始化阶段和本机早期开发数据。

## F29 · 无参数启动成功后，本机实例记录与玩家外观仍不可用

`66e4d92` 的工件用默认路径能显示窗口和“开始游戏”标题。默认数据目录中的 18 份早期 `instance.json` 仍缺少合并后的 `settings`，导致实例列表为 0，18 条读取错误。Rust 列表仍返回文件中的历史选中 ID，左侧外观使用这个 ID 读实例时失败。首页把 0 个可读实例显示为首次使用，通用提示指向缺少这批诊断详情的“运行与诊断”。

这批记录引用的游戏目录全部存在。副本按当前字段复验为 18 条可读记录、0 条错误、原选中 ID；另有两个实际未安装或文件不完整的版本。故障证据见 `<workspace>-ui-polish-2026-11-17/record-recovery/candidate-readback.json`，真实数据恢复与坏记录窗口复测见同目录 `actual-readback.json` 和 `webview-acceptance.json`。此例涉及本机既有开发记录和其界面反馈。

## F30 · Java 清单读取失败被显示为零个运行时

`03f77ec` 使用本机默认数据时，`java/inventory.json` 缺少现行格式要求的 `schema_version`。同一清单内的三套 Microsoft Java 17、21、25 实际存在。`list_java` 和 `instance_java_statuses` 读取同一份清单失败。旧页面把失败显示成“本机 Java · 0 个”，并在两个位置重复展示与解析错误无关的通用提示。此前看到清单标题的验收没有确认运行时行或实例选择器。

证据见 `<workspace>-ui-polish-2026-11-17/java-recovery/candidate-readback.json`。原文副本验证可以展开文件路径和解析原因，且保留原文件。真实目录验证重新扫描后识别三套 Java 和 18 个可用的实例下拉框。见同目录 `webview-fixtures.json`、`webview-actual.json` 和 `default-launch.json`。

## F31 · 默认版本池随启动选中项变动并隐藏可读实例

`b7639ac` 的工件用本机默认数据启动。首页选中受管实例后，实例库按当前选中项决定默认池，只显示 2 条受管记录。Java 和实例服务能读取另外 16 条。此前的窗口验收只断言当前池行数大于零，因而漏掉这项不一致。

同一工件的「扫描本机」直接遍历固定卷。截图在下载缓存时已扫描 82,752 个目录。扫描之后，原有 18 条记录仍可读且无记录错误，另登记了来自 26 个开发样本及测试目录的 77 条记录。来源、登记文件和恢复前后的哈希在 `<workspace>-ui-polish-2026-11-17/function-audit/scan-metadata-plan.json` 与同目录 `scan-metadata-restoration.json`。

## F32 · 真实 NeoForge 整合包的可读 Mod 元数据被跳过或误报

实例库修复版的实机复验读取本机 ATM10 的 479 个 JAR，出现 4 条告警。3 个 JAR 只因总大小超过 64 MiB 被跳过，归档读取器实际使用可寻址的文件与大小受限的元数据条目。另一个 JAR 同时有 0 B 的 `META-INF/mods.toml` 和 4,218 B 的 `META-INF/neoforge.mods.toml`。旧顺序先尝试 Forge 占位条目，使元数据可读的包仍留下告警。证据见 `<workspace>-ui-polish-2026-11-17/function-audit/window-before-mod-fix.json`。

## F33 · 接手摘要丢失未暂存标记

在 `64f710c`，首条 Git 状态为 ` M agents/CURRENT.md` 时，brief 对整段 stdout 调用 `trim()`，首列空格被删，无法按 Git 的两列格式读出归属。回归见 [brief.test.mjs](../scripts/brief.test.mjs)，同一 linked worktree 分别断言暂存前后的完整状态。

## F34 · 未标记编码的 GBK 整合包路径与版本 JSON 的中文 ID 不一致

2026-11-18，Windows 自带 tar 生成的隔离 ZIP 在中央目录以 GBK 字节写入版本目录「云杉溪谷」，通用标志为 0，且未写 Unicode 路径扩展。启动器接收到的目录名是「╘╞╔╝╧¬╣╚」，与 UTF-8 版本 JSON 内的 ID 不符，安装任务进入 failed。证据见 `<workspace>-design-20261118/validated/window-lifecycle.json` 及该报告 fixture 下的 `local-probe.zip`。整合包条目名称入口在 [PackArchive](../crates/ylmcl-orchestrator/src/zip/pack.rs)。

同内容用标记 UTF-8 的 ZIP 文件名复测，`02f96b2` 的桌面窗口完成导入安装和 Java 样本启动，见 `<workspace>-design-20261118/02f96b2/window-lifecycle.json`。失败范围为上述未标记编码的样本，涉及整合包归档名称解码。

## F35 · 下载中心滚到列表末尾时整个桌面窗口继续滚动

在 `aac251b` 对应的 Windows WebView2 桌面工件中打开 Modrinth 热门模组。窗口高 820 CSS 像素，首批 20 项使文档高度达到 2031 像素。列表到底后继续滚轮，文档又滚了 1211 像素，标题栏与侧栏的顶部都移到视口外。旧窗口测量及截图在 `<workspace>-resource-scroll-20261118/before/`，对应的真实窗口复测在同目录的 `after/`。回归覆盖提前续页、失败重试、来源切换、详情返回及滚到末页后的窗口边界，见[资源浏览测试](../frontend/tests/native-resource.browser.mjs)。

## F36 · 整合包封面被加载器图标替代

在 `94094bc`，GTNH 的 Prism 导出包在实例根目录用 `instance.cfg` 的 `iconKey` 指向 PNG，导入器只保留了游戏目录与启动元数据，实例库显示 Forge 铁砧。另两份已导入实例（Construct Technological Innovation、龙之冒险）在 `kubejs/config/packicon.png` 有可解码原图，旧版封面发现逻辑跳过了该位置。GTNH 的包内原图和本机恢复文件 SHA-256 均为 `2767f0cd106b79417f6cb7910694ab3fe282093d43207fa94c390d8c02d66c2c`。

同批实例还表明按任意 `logo.png` 或 `pack.png` 匹配会选错：落幕曲的 FancyMenu 资源中有赞助商标志，GregTech Leisure 的 PackMenu 资源里有工具自身标志。回归覆盖 Prism 元数据、个人实例游戏根目录和只读封面入口，见[导入测试](../crates/ylmcl-app/src/modpack.rs)。

## F37 · 旧窗口清除另一窗口已重试完成的任务

在 `986f660`，第一个 AppService 留着失败任务，第二个 AppService 重试同一任务并成功。第一个服务随后执行清除，错误地返回成功并删除新一轮的记录。文件锁只能证明当时没有执行者，不能证明内存中的执行代次与磁盘一致。修复前断言失败保存在 `target/review-stale-before.log`；双服务回归见[任务测试](../crates/ylmcl-app/src/tasks.rs)。

## F38 · 同一数据目录被重复授予首次扫描资格

在 `986f660` 的扫描标记实现上，12 个独立调用者同时读取空的临时数据目录，12 个调用都得到首次扫描资格。单次文件替换是原子的，读取、判断和替换的组合没有互斥。版本池登记也有读改写过程，原有互斥量只覆盖同一服务实例。复现见 `target/audit-scan-before.log`；回归同时断言首次扫描资格只有一个、12 个根目录均已保留，见[版本池测试](../crates/ylmcl-app/src/version_pools.rs)。

## F39 · 首页长期持有已完成下载的结果正文

在 `6fe6a3f` 的 Windows 桌面工件中，用隔离数据分别启动空历史和含 192 条成功记录的首页。每条测试记录带 256 KiB JSON 字符串，合计 48 MiB。静置 15 秒后，空历史两次测得主进程私有工作集 31.8、31.9 MiB，有历史时为 83.4、82.3 MiB。未打开任务详情。应用服务启动时逐个解码检查点并把完整记录保留在任务表，已结束的本次下载也保留完整 Job。该数据规模属于合成压力用例。原始计数见当前工作树 `target/resident-audit-{0,192}-{1,2}.json`，回归覆盖释放后读取详情、完成后等待和写盘失败时保留结果，见[任务测试](../crates/ylmcl-app/src/tasks.rs)。

## F40 · 减少动态效果使侧栏人物失去鼠标跟随

在 `1089437` 的真实 Windows WebView2，默认设置下分别向窗口左侧和右侧移动鼠标，侧栏玩家画面不同。打开系统或启动器的「减少动态效果」后，两处鼠标位置对应的人物裁图完全相同。组件将这两个设置作为注册指针监听的前提。另外，通过 WebGL 测试扩展显式丢失并请求恢复上下文后，旧窗口的上下文仍处于丢失状态。记录见当前工作树 `target/player-ship-before.json`、`target/player-ship-before-gpu.json`，回归见[人物交互测试](../frontend/tests/player-follow.browser.mjs)。

## F41 · 命令行返回后调用方仍等待 Windows 管道结束

在本机用 Node 子进程捕获套件 CLI 的标准输出。首次握手已写出 JSON，CLI 正常退出，调用方的 `close` 却比 `exit` 晚约 60 秒，恰好等到空闲管理进程退出。后台管理器继承了调用方的句柄。限定不继承句柄后，独立 CLI 请求可以立即接续，JVM 在原管理器下保持同一 PID。复验见[套件真进程测试](../scripts/server-suite-smoke.mjs)。

## F42 · Java 无法从部分 Windows 规范路径加载 Fabric 安装器主类

2026-11-24，SmoothServer 1.21.1 在套件临时目录下载完 Fabric 安装器。Java 21 以 `-jar` 接收带 `\\?\` 前缀的安装器绝对路径时退出 1。把相同的安装器放在工作目录下并传入相对文件名，Fabric 可以生成服务端启动 JAR 与库。原始失败回执在 `<workspace>-suite-validation/catalog-first/install.json`，独立复验在 `<workspace>-suite-validation/fabric-debug/`。此问题涉及 Java 加载 JAR 的路径，Windows 文件读取与 SHA-1 校验在上述路径上正常。

## F43 · CurseForge 的预装服务端 ZIP 不一定单独声明加载器版本

2026-11-24，Create+ 的 Minecraft 1.16.5 发行版 `3413233` 关联一个可校验的服务端 ZIP。该包已附带 `server.jar`、Forge 库和原版服务端 JAR，归档根目录既没有 `variables.txt`，也没有按版本命名的加载器安装器。仅依赖这两类文件导致新建服务端在校验完成后失败，见 `<workspace>-suite-validation/window-mDoGAX/creation-result.json`。校验原包得到的 `server.jar` 清单主类为 `net.minecraftforge.server.ServerMain`，完整库与模组文件可以保留。复验登记结果在 `<workspace>-suite-validation/catalog-create-plus-live/creation.json`。

同一隔离副本的 Forge 36.2.0 用 Temurin Java 8u512 启动时，在 `ManifestEntryVerifier` 构造调用报 `NoSuchMethodError`。主控用作者批处理列出的 JVM 和游戏参数独立复现，日志 `run.log` 与 `publisher-start-command.log` 均在上述验证目录。

## F44 · 打开套件管理后停用又要求退出控制台

在 `8d384ff` 的 Windows 桌面工件中安装上一版签名套件，打开服主控制台，进入套件管理并调用停用。此时没有运行的服务器，控制台此前的握手已拉起管理器。旧宿主将管道存在视为套件繁忙，拒绝停用并要求退出约一分钟，重新进入控制台又会拉起管理器。证据在 `<workspace>-suite-validation/window-EXJDqb/legacy-deactivate.json`。修复后玩家侧可直接进入套件管理，空闲的新版管理器收到切换请求后立即退出。

## F45 · 服主控制台等待热门整合包时吞掉点击，切换来源后仍显示旧来源

2026-11-25，在产品提交 `f994960` 的 Windows 交付件与配对签名套件中，使用独立数据目录，从「新建服务端」点击「社区整合包」。真实 Modrinth 请求从点击到页面解除忙碌实测 2315 毫秒，返回 18 项。等待时触发「返回我的服务器」、Paper、「搜索」三个按钮，均未切页或发起新请求，返回按钮当时为启用状态。同期 iframe 收到 370 次动画帧回调。列表返回后再次点击返回成功。见 `<workspace>-suite-validation/window-h0mYDW/interaction.json`。

另一独立窗口在请求期间切换来源，选框已显示 CurseForge，列表首项仍为 Modrinth 回执中的同一项目。再次打开热门目录，在套件仍忙时点击外层「玩家启动器」，9 毫秒后观测到已退出套件。见 `<workspace>-suite-validation/window-Uxhexa/source-and-shell.json`。套件通用按钮持有全局 `active` 直到异步操作结束，来源变更也经该按钮提交。现有真窗目录脚本主动等待该标志清除才点击。上述时间为本机单次观测。

修复后，Windows 签名套件在目录请求未返回时可以返回、改搜及切换来源。受控乱序回执覆盖旧成功、旧错误、离页后回执、重复查询和续页重试；实源真窗另验 Modrinth 和 CurseForge。连续五次在真实热门查询等待期间点击返回，从触发点击至第二次动画帧回调分别为 7.2、10.1、10.7、10.9、10.5 毫秒。原始样本在 `<workspace>-suite-validation/catalog-navigation-final/window-ZyDigG/navigation-timing.json`。

## F46 · Paper 在线目录响应慢时，套件无法立即停用

2026-11-25，服主界面重构验收中，`<workspace>-suite-validation/server-workspace-ui/window-JYbaTC/` 的真实 Paper 版本选项未在真窗脚本的约 54 秒观察窗口内出现。同机直连 Paper 目录曾在 TLS 握手失败，随后独立探测获 HTTP 200，`window-RiXlkn` 的在线真窗重试通过。另一次未使用目录桩的界面验收留下在途 Paper 请求，离开新建页后立即停用曾返回「有套件操作正在执行」。Paper 目录使用管理器代理并占用共享套件租约，界面切换不终止该请求。对照目录桩验收 `window-LMPwWt` 通过空闲停用及旧包升级。此记录只覆盖在途目录查询与套件切换，无运行中 JVM。

## F47 · 停用成功后跨模式重挂载会清除抽屉回执

扩展抽屉原型把停用提示存在抽屉组件自身。从服主端停用成功时，应用回到客户端并重新挂载抽屉，用户看不到回执。初次浏览器回归在等候「套件已停用」时超时，日志见 `<workspace>-suite-validation/extensions-cockpit-final/browser.log`。回执改由 App 的扩展状态持有后，浏览器与 Windows 真窗均可见提示，且服主端标签已隐藏。

## F48 · Node 直接启动带 Windows 扩展前缀的 Java 路径时可能使 HotSpot 退出

2026-11-25，`suite_prepare_java` 为 Minecraft 1.20.5 返回本机 Microsoft Java 21.0.7 的 `\\?\` 规范路径。验收脚本用 Node `execFile` 直接以该字符串执行 `-version`，HotSpot 在 `classLoader.cpp:368` 报 `jimage file name is null`。错误报告见 `<workspace>-suite-validation/jvm-terminal/window-xgRrMO/hs_err_pid64324.log`。复验沿套件使用的 Rust `Command::new` 进程边界，完全相同的路径成功输出 Java 21，见 `window-pw2v84/java-preparation.json`。此反例针对 Node 验收工具的可执行文件参数，和 F42 的 JAR 参数有不同边界。

## F49 · 备份页读取历史时过早显示可点击的创建按钮

2026-11-25，时光机初版 Windows 回归在进入页面后立即点击「创建备份」。当时备份列表请求仍持有通用按钮的操作锁，点击未发出备份命令，隔离目录 `<workspace>-suite-validation/config-time-machine/window-3FNeXx/` 的服务日志只有启动与停服。修复后等历史回执到达再绘制创建按钮，最终真窗 `window-oJvOdI` 验过首次备份和两次局部恢复。

## F50 · 并发下载流需要在事务落盘期间继续推进

2026-11-26，用单一循环交替等待并发下载流和事务写入，串行取消用例出现取消后仍开始第二个文件。熔断测试另一次计入了两个十秒超时的请求。失败见 `<workspace>-suite-validation/performance-delivery/rust.log`。修复后网络准备与串行发布由两个并行推进的 future 和容量为一的通道连接，串行测试模式用逐项回执控制准入。复测见 `<workspace>-suite-validation/performance-release/workspace-tests.log`。

## F51 · WebView 调试端口先于页面和 IPC 初始化就绪

2026-11-27，`4dc96f4` 的 Windows 最终工件真窗脚本连接 CDP 后立即访问相对图片 URL 或调用 Tauri IPC，分别遇到 URL 解析失败和 `__TAURI_INTERNALS__` 未定义。当时调试目标已出现，页面仍未完成导航。两个脚本分别增加实际页面与 IPC 就绪条件。相同工件复验通过，记录见 `<workspace>-suite-validation/performance-verified/suite-window.log` 和 `game-window.log`。

## F52 · Forge 整合包下载后因安装器 Java 未配置失败

2026-11-27，`4dc96f4` 上的 Modrinth BattleArmory TACZ 26.0.5 完成压缩包和 90 个文件校验，Forge 47.4.22 处理器阶段返回 `no installer java is configured`，本机已有已探测的 Java 17。历史任务同时把完成的覆盖文件解压显示为 `0 / 1`。新版按加载器选择 Java，经真实整合包与缓存校验复验六个处理器和提交，证据见 `<workspace>-suite-validation/client-java-ui-20261127/battlearmory-window.log`。

## F53 · GTNH 旧式整合包版本文件丢失 Java 兼容性声明

2026-11-27，本地 GTNH 2.8.4 的旧式扁平版本 JSON 保留了 RetroFuturaBootstrap 主类和 lwjgl3ify 2.1.16 补丁，缺少 `javaVersion` 和继承声明。通用回退得到 Java 21，本机固定的 Java 25 被拒绝。原发行包 `patches/net.minecraft.json` 给出 `17, 21, 23, 24, 25`。新版真窗用同一版本 JSON 和实际 Java 清单确认固定的 Java 25 可选。证据见 `<workspace>-suite-validation/client-java-ui-20261127/dialog-window.log`。

## F54 · 安装回执打开了另一条下载任务

在 `ce90306` 提交游戏版本安装，同时另有下载任务进行中。点回执里的「查看下载任务」只打开任务总页，详情按默认优先级显示其他任务。浏览器以另一条活跃任务和不在首屏的目标任务复现。修复后回执携带任务 ID，Windows 真窗复核了本地整合包回执、历史选择与返回。证据见 `<workspace>-suite-validation/client-ux-audit-20261127/` 的 `before.log`、`browser-final.log` 和 `desktop-window.log`。

## F55 · 切换版本设置标签后丢失读取失败与重试

在 `ce90306` 打开实例概览，版本设置读取失败后切到「设置」。标签切换清掉通用错误，页面显示持续加载，实际没有在途读取。受控失败时用原组件复现重试入口消失。新版独立保留读取状态，切换后可重试并编辑。证据见 `<workspace>-suite-validation/client-ux-audit-20261127/before-switch-settings.log` 和 `browser-final.log`。

## F56 · Java 下载期间弹窗挡住下载任务页

在 `ce90306` 缺少 Java 时选择「下载并启动」。下载未结束时，弹窗的关闭路径和操作按钮全被禁用，用户无法进入任务页查看或取消。受控挂起的下载已复现。新版 Windows 真窗验证了后台继续、进入任务页及取消实际 Java 下载。证据见 `<workspace>-suite-validation/client-ux-audit-20261127/desktop-window.log`。

## F57 · 版本库读取失败后没有就地重试

在 `ce90306` 打开游戏实例时版本池读取失败，页面显示报错，文件夹工具只提供新增或扫描动作。新版在原列表提供重新读取。浏览器复验首次请求失败后原地恢复列表。证据见 `<workspace>-suite-validation/client-ux-audit-20261127/browser-final.log`。

## F58 · 点击启动游戏后启动器先于游戏窗口消失

在 `53c6ded`，Windows 桌面壳收到 JVM 创建成功回执就销毁 WebView。隔离测试 JVM 先输出启动日志，六秒后才显示桌面窗口。基线在这段时间内已销毁启动器，界面无法显示等待进度或无窗口退出。见 `<workspace>-suite-validation/launch-window-20261127/before.log`。复验入口是 `scripts/game-window-reclaim.mjs`，覆盖延迟显示、继续等待、保留启动器和窗口出现前退出。

## F59 · 回收 WebView 后丢失原页面路由

在 `00cacf7` 的交付版中，从带实例参数的诊断页启动游戏，游戏退出后启动器重建成功，页面却回到默认入口。新增的 Windows 路由断言在旧产物上超时。新版在回收前保留 hash 路由，属于同一个宿主进程内的窗口交接。对照见 `<workspace>-suite-validation/architecture-followup-20261128/route-baseline.log` 和 `route-candidate.log`。

## F60 · Properties 表单显示已被续行属性覆盖的旧值

在 `00cacf7`，同一属性先写单行值再写多行续值时，可视化表单跳过续行，仍显示旧值。源码中的无分隔符属性也不显示。新版表单隐藏被续行覆盖的旧值，可编辑裸键和转义键，源码模式保持续行。对照见 `<workspace>-suite-validation/architecture-followup-20261128/properties-baseline.log` 和 `suite-config-focused.log`。

## F61 · 持续输出淘汰已选日志行时原生选区折叠

2026-11-29，在 `037c363` 的服主终端与虚拟列表 JS 上，用两份新建的 Edge 158 headless profile、真实 DOM Range 和受控 logTail 回执各复现一次。满 1,000 行时选中 0010–0012，累计追加 5 行后仍能读到原三行，累计追加 13 行并淘汰这三行后选区折叠为空。初选 0990–0992 的同条件对照始终保留原文。暂停自动跟随和临时挂载当前所有行仍允许数据淘汰移除选区端点。本实验未操作系统剪贴板或真实 JVM，原有静态尾部真窗选择结果继续有效。调查阶段只记录现象。[原始观测](../docs/research/systems-probes-2026-11-29.json) · [复现](../docs/research/probe-live-selection.mjs)

## F62 · 从启动前失败进入诊断后丢失本次原因

2026-11-29，当前工作树的 native 模式 React 构建在隔离 Edge 中显示了受控启动错误“磁盘空间不足”。点击首页“查看运行与诊断”，仍是同一份游戏，但错误不再显示。无历史时出现“还没有运行记录”，预置一次正常退出时，读取的是该次旧日志。两种视口、两轮结果一致。该入口只传游戏 ID，首页错误在组件内，当前本机日志入口选择最近的游戏会话。测试未填满磁盘、未运行 JVM。产品待修。[观察记录](../docs/research/client-journeys-2026-11-29.json) · [复现脚本](../docs/research/probe-client-journeys.mjs)

2026-11-29 客户端实施后，启动前错误由 app 按实例和尝试登记。浏览器回归包含旧的正常会话，并断言本次错误页面调用旧日志的次数为零。原观察保留为修改前证据。

## F63 · 失效的诊断目标会选中另一份游戏

同一批隔离浏览器中，两份游戏并存时，合法的指定目标“河谷手记”正确。进入带有不存在的 `instance=deleted-game` 的诊断地址，页面显示第一份“林间生存”并启用它的启动按钮，未提示原目标失效。实验构造的是失效链接，没有删除实例，也没有发出启动命令。该问题限带有明确但缺失目标的入口。[诊断页选择逻辑](../frontend/src/pages/NativeMaintenance.tsx) · [观察记录](../docs/research/client-journeys-2026-11-29.json)

2026-11-29 客户端实施后，显式失效目标显示重新选择，原地没有启动其他实例的按钮。选择新目标后，地址也记录玩家的新选择。

## F64 · 双来源续页被尚未返回的一方阻住

在“全部”来源下，首批各 10 项。滚动使两个来源都请求 offset 10，Modrinth 桩已返回 10 个不同的新项目，保持 CurseForge 桩在途。跨过两次动画帧后，界面仍只有 20 项，放行后成为 40 项。两轮、两种视口一致。当前批次等待两方回执汇合后才写入列表。该观察证明混合目录的等待条件，单站浏览的等待和实际网络速度需另测。[续页合并](../frontend/src/pages/ResourceResults.tsx) · [复现脚本](../docs/research/probe-client-journeys.mjs)

2026-11-29 客户端实施后，双源分别取页，同帧到达才交错。用受控慢来源确认快来源的新行已可见、首行未换位，分页可到 100 项，每个来源与游标只请求一次。[浏览器回归](../frontend/tests/native-resource.browser.mjs)

## F65 · 上次管理的服务器失效时自动切换到另一台

2026-11-29，在服主套件的现有页面中，让宿主返回一个已移除的记忆目标和两台仍存在的服务器。界面选中第一台“河谷生存”，进入控制面板，其“保存并关闭”已启用。记住的“插件试验服”仍存在时会选中该服。两种窗口均复现，未发出启动或停服请求。适用于带有上次明确目标的恢复路径。[服务器选取](../server-suite-ui/console.js) · [观察记录](../docs/research/server-experience-2026-11-29.json)

## F66 · 隐藏最近备份后其读取仍阻塞控制面板操作区

2026-11-29，在隔离 Edge 中为“运行中”的服关闭最近备份展示，返回当前状态、偏好和维护草稿，单独暂缓备份历史。两次画面刷新后已有状态文字，操作区仍无“保存并关闭”。放行备份回执后操作区出现，页面仍然隐藏最近备份。两种窗口均复现。已证实请求之间的等待关系，真实磁盘耗时未测。[控制面板](../server-suite-ui/dashboard.js) · [复现](../docs/research/probe-server-experience.mjs)

## F67 · 启动参数的唯一 JAR 预选包含 Java 代理组件

2026-11-29，在 `11668a2` 检查一份正常运营服务器提供的独立开发参考拷贝。唯一 JAR 的清单声明代理入口，未声明 `Main-Class`。将该文件名单独传入工作区真实的 `launchJar` 选择函数，且不给已保存的核心，它会返回该代理文件名，启动参数页用此结果初始化“服务端 JAR 文件名”。这是候选预选层的观察，实验未执行 JAR、注册目录或启动游戏服。现有受管整合包和服主已指定核心的路径不在本次观察之内。[选择及使用位置](../server-suite-ui/dashboard.js) · [参考分析](../docs/SERVER-EXPERIENCE.md#一份正常运行服的开发参考拷贝)

## F68 · 安装期间启动丢失占用任务编号

2026-11-29，客户端候选 `58c3352` 的整仓回归中，正在安装时再次启动，偶尔先遇到发布锁，返回 `InstallFailed`。原有约定要求返回 `InvalidArgument` 并给出占用此实例的任务编号。启动现在先取得实例运行权限再补登记。原回归与登记滞后复测分别通过。[受控并发用例](../crates/ylmcl-app/tests/app_service.rs)

## F69 · 前端开发服务器监听了原生测试持有的游戏锁

2026-11-29，Windows 上同时运行浏览器与独立 Tauri 检查时，Vite 在 `frontend/src-tauri/target/test-tmp` 的运行锁上收到 `EBUSY`，浏览器检查进程退出。前端监听配置已排除原生工程，随后并行复跑通过。观察限开发和测试服务器。[开发服务器配置](../frontend/vite.config.ts)

## F70 · 调试目标列表可能省略已恢复页面的地址片段

2026-11-29，同一份 Windows 客户端在回收并重建 WebView2 后，调试器目标列表返回窗口根地址。重新连接该窗口，页面自己的 `location.hash`、诊断标题和可见实例选择器均指向原游戏。仅据目标列表断言会误报路由丢失。真窗回归现核对页面地址和可见选择，F59 的产品验收口径继续适用。[窗口回归](../scripts/game-window-reclaim.mjs)

同轮另一次 Windows 提前退出探针卡在读取启动日志的调试回执上，独立游戏进程日志已写入退出码 7。原轮询按次数计限，单次调试调用本身可能超时，实际等待超过预期。回归现按墙钟限时并报告断连，重开隔离窗口后原断言全部通过。该次调试连接中断的根因尚未确认。

## F71 · 并发下载的发起顺序不能保证熔断测试的完成顺序

2026-11-29，Windows 回归曾先观察到失败比例触发熔断，另一次在连续失败前已有两条挂起请求等到超时。用例原先仅靠失败响应延迟 150 毫秒假定成功文件已经处理完。改为观察 26 个成功文件已完成、挂起请求确已到达，并单独放行 10 个失败响应。三次独立复测均在 40 个请求仍挂起时触发原有熔断，仍要求准确的失败数量、原因和中止时限。[并发验收](../crates/ylmcl-orchestrator/tests/install_orchestrator.rs)

## F72 · 服务器停止时把没有回答显示成权限未定义

2026-11-30，Windows 普通用户窗口中，给已经停服的测试工作台查询 `test.fly`。管理器回传 `not_running`，没有插件决定。候选 `f47f860` 的页面却显示“未定义”。JavaScript 查表时将缺失字段转成了同名字符串键。验收分别断言停服为“未知”，以及真实 LuckPerms 对未配置节点明确回答 `undefined`。旧图形结果在本机工程验收目录的 `before-unknown.log`。[签名套件真窗回归](../scripts/server-duty-window.mjs)

## F73 · 两棵同名源码树共享 Cargo 输出时，成功返回仍可能拿到前一树的程序

2026-11-30，在 A 盘准备两个同名同版本的小 Rust 包，入口分别打印 `a` 和 `b`。两份源码先写好，再让两次 release 构建使用同一个显式目标目录。实际依次从 A、B、A 树构建并启动时，三次均打印 `a`。本例限定为本机文件时间和这组 Cargo 输入。故障注入工件和正式工件应使用独立输出并核对实际载荷。此次交付的签名管理器与正常重编程序的机器代码段相同，故障注入程序的该段不同。复现和分段指纹位于本机工程验收根的 `shared-target-check/result.json` 和 `binary-rebuild.json`。

## F74 · 创建副本时的世界摘要不能代表后来每一次运行

玩家后端候选以 `4d4660a` 为基线。早期受控回归把候选副本箱子从 7 改为 9，基线仍是 7；两个副本各运行两次，早期实现仍把它们视为相同世界条件并给出重复退出差异。它只在创建时记录世界摘要，运行时仅比较配置。此处退出由测试进程产生，并非真人进世界证据。现在每个样本从模板独立复制、对实际复制的环境及世界取摘要；改写一个运行副本不影响下次，改模板后只给原始观察。[回归](../crates/ylmcl-app/tests/player_backend.rs)

## 追加口径

只追加新的负面事实或有证据的纠正，写条件、错误做法、结果、证据与适用边界；发生修复只更新状态，不在这里发展成功方案教程。未量化瓶颈、Rust/PCL2/Steam推测比较、未确定的安装器兼容范围不进入“已证明失败”。

## F75 · 首页的导入弹窗依赖是否先访问下载中心

在 `07fafa3` 加接手时的工作区改动上，用 Edge、原生前端和 IPC 样本，从首页首次打开“导入整合包”，表单内边距为 0，操作栏为普通块；先访问下载中心再返回，同一入口的表单内边距为 18px / 22px、操作栏靠右排列。该表单使用了仅由下载中心引入的样式。截图见 `<workspace>-suite-validation/player-visual-20261201-87d1/before/import.png`。新版由导入组件直接加载样式；同入口渲染见同目录 `after/import.png`。本反例不说明所有弹窗的首次打开均缺少样式。

## F76 · 隔离桌面窗口验收：进程主窗口探针没观察到一次最小化

2026-12-01，在 Windows 普通用户候选 `6727b3475e3b` 上，用生成的延迟 AWT 测试窗口启动已登记实例，要求游戏最大化、启动器最小化后恢复。逐次启动 PowerShell 并用进程 `MainWindowHandle` 读取 `IsIconic` 的验收在 45 秒超时；测试 JVM 同期已打印最大化状态并正常退出。同一工件与隔离实例再试，直接查询启动器主窗口自身的原生状态，先为 false，游戏窗口出现后连续多次为 true，进程退出后回到 false。首轮未观察到转换的具体原因未定，不据此断言 Win32 查询错误或所有最小化行为正确。见本机验收目录 `<workspace>-suite-validation/startup-defaults-eb467eb/` 下的 `window-verified.log`、`min-observe.log` 和[窗口断言](../scripts/startup-defaults-window.mjs)。

## F77 · 格式上限被当成本机内存

产品提交 `c924cd1` 的「游戏默认值」给固定额度滑杆和数字框直接传 65536 MiB。用户在安装 32 GiB 的 Windows 机器上拖到末端，摘要为 64 GiB、状态为「尚未保存」；该截图不证明已启动或占用 64 GiB。修正版真窗与独立系统查询均读到系统可见 31925 MiB，两个设置入口都采用该上限。隔离数据验证旧的 65536 可读取并提示修正，未被静默覆盖；调整为 6144 后重启读回。证据位于 `<workspace>-suite-validation/memory-cap-6feedcd/verification.json`。此上限不代表推荐把全部物理内存给游戏。

## F78 · 短窗口中的通知正文拦住下载操作

2026-12-01，第二版工作树的 Edge 原生 IPC 样本中，「下载并安装」按钮已经可用；点击等待期间上方通知的正文一直占用命中区域，回归超时。见本机 `workbench-v2-c6c4392/browser.log`。现在只有通知里的链接和关闭按钮接收指针，正文可穿透；同路径及全套浏览器回归见 `browser-verified.log`。这不是安装后端失败，也不表示所有视口都有重叠。

## F79 · 创建确认把安装器 Java 存成了游戏 Java

在 `a3d752d` 的桌面创建表单中选择「安装器 Java」，请求构造把路径写进 `instance.java`；创建用例生成的安装任务只转发来源设置，没有对应的安装器路径。这是由两个实际消费者确认的错接，不证明某个 Forge 安装器一定运行失败。现在浏览器断言路径只在 `installer_java`，持久化用例还独立读取任务配方和新实例，检查安装器路径未写进游戏配置。

## F80 · 启动前命令退出被显示为通用文件／磁盘故障

在 `a3d752d` 基线上的第三版隔离 Windows 初测中，给目标实例设置返回 9 的前置命令。记录中没有游戏会话，但诊断主提示叫玩家检查文件路径和剩余空间。见本机 `player-journeys-a3d752d/game-window-DxZ7q3/failure.png`。修正后分别触发实例与全局命令失败，提示给出来源和退出码；从匹配的表单保存，返回原记录，再用新尝试启动了同一测试 JVM。见 `local-repair-final.log`、`global-repair-final.log`。其他无来源标记的历史错误不能据此推断是全局或实例命令。

## F81 · 一条长 Mod 描述会把整页按钮推出窗口

用户的 Sodium 截图中，横向越过版本横幅的不只是描述，搜索和批量操作也伸出了右边界。以 `eaea56a` 工作树的原生前端在隔离 Edge 中复现：1140 CSS 像素窗口，内容区可用 917，长说明（同一句英文重复 7 次）令横向滚动宽度达到 4750；文字子项自身已经设置了省略，外层隐式网格列仍按不换行内容计算最小宽度。修正为可收缩的工作区列之后，同一输入读回 917 / 917。390、660、900、1440 像素亦验过；真实 Fabric 实例的 Sodium 行在普通用户桌面窗口核过右侧开关与选中状态。这里验证的是布局，不是所有 Windows DPI 或屏幕组合。见 [流程回归](../frontend/tests/verifyModJourney.mjs) 和本机 `<workspace>-suite-validation/operator-desk-eaea56a/mods-before-1140.png`。

## F82 · 校验完成后重绘快照，结果又藏回了按钮后面

以 `0106d82` 为基线的工作台首轮 Windows 隔离候选：选一份真实快照，展开核对材料，执行逐文件校验。文件校验成功后清单重新读取，重建的操作面板却默认收起，服主看不到刚请求的结论，实窗可见文字断言超时。保留当前快照的展开状态后，同一链路读到文件指纹一致，切换到另一份备份仍使用它自己的状态。见本机 `operator-workspace-0106d82/ui-1.log` 与 `workspace-acceptance.log`；不据此推断后台校验曾经失败。

## F83 · Windows 本地回退点仓库不能把后端名称当作路径前缀

对新建的隔离世界仓库使用 rustic_backend 0.8.0（仅本地后端）时，把 `local:` 拼在 Windows 绝对路径前，首次初始化把前缀当作文件名的一部分，返回系统错误 123。改为传真实绝对路径后，重新打开仓库、多维度恢复及移除旧点后再恢复通过。该反例只针对这次选用的本地后端与 Windows 路径，不据此推断其他后端的 URI 规则。见本机 `light-backups-95efc7f/point-test.log`、`manager-verified.log`。

## F84 · 在线落盘后直接复制，会把同一个物品恢复两次

在隔离 Paper 1.21.1-133 上，测试服确认 save-off、save-all flush 完成；随后在同一个 tick 把箱中的一颗钻石转入在线协议玩家背包并正常退出，再用真实 rustic_core 引擎读取活目录。独立还原并重新加入后得到箱子 1 颗、玩家 1 颗。常规组重复出现；在取到真实 Windows 卷影后再转移并退出的对照组恢复为箱子 1 颗、玩家 0 颗。进程没停、文件逐一能读、服务端确认已保存，均不等于多文件属于同一游戏时刻。详见[样本、适用边界和测量记录](../docs/research/hot-backup-paper-1.21.1.md)。

## F85 · Forge 快照取点不能只凭目录枚举属性确认文件内容

Windows / Forge 1.20.1-47.4.0 下，首次在线样本在 flush 后复制 `world/poi/r.-1.0.mca`，枚举属性与实际复制后的大小/重读属性检查未通过（`forge-capture-20261201-220752/player-YPtaws`）。单次样本未区分是枚举属性滞后还是异步写入，不能简单删掉检查。改为在同一游戏线程边界再次核对目录成员和逐文件字节，只发布完整固定视图；[恢复验证与限制](../docs/research/hot-backup-forge-1.20.1.md)。

## F86 · 收到开服成功日志不等于取得了两 tick 之间的保存边界

在隔离 Paper 1.21.11-132 上，游戏已经就绪，但沿用 Paper 1.21.1 的等待方法名时，没有收到能力回执。对该服的主线程取栈并核对其实际代码，发现顶层循环通过另一个方法进入等待并处理任务。补充这个有依据的语义入口后，仍验证线程身份、拒绝重入，并成功把主世界/下界/末地作为同一回退点恢复重开。不能用“该版本开过服”或“已在主线程”单独推断可安全捕获。参见[通用组件的验证方法](../docs/research/generic-world-points.md)及本机 `fabric-general-1ee36b2/portable-UpMlTi/paperNew/result.json`。

## F87 · 有 Fabric API 类的服务器，实际可能由 Forge 驱动

在 Hocraft-Sv 2.0.6 / Forge 47.4.0（86 个模组文件）上，候选实现探测 Fabric 兼容 API 时收到 `UnsupportedOperationException`，导致同一服的原生 Forge 生命周期未被使用。实窗 `fabric-general-1ee36b2/window-wAzucr` 的本次会话留下 `unavailable` 而非成功回执。修正后复用同一真实整合包，`window-TGPTgO` 写出 `capable=Forge`，在原生界面取点、在线恢复副本并停服关闭成功。不要按类名、包名或已加载 API 的数量判定实际游戏实例。

## F88 · 指针进入控件之后，仍可能收到最后一次滚动事件

Edge 中进入实例设置或展开全局 Java 选择，让页面滚到控件后悬停。早期候选在 `pointerover` 后收到 main 的 `scroll`，清除了显示计时，指针保持在选择框上而提示始终不出现。`action-hints-98af009/interaction-events.log` 留有实际事件顺序；修复后同一控件仍被指向时重新计时，移走则取消。[浏览器交互断言](../frontend/tests/verifyLaunchDefaults.mjs)另验标签、键盘与快速划过；没有对其他浏览器的事件排序作保证。

## F89 · 切换离线实例会重建侧栏人物，而非重载整个窗口

基线 `47d19fb`：在两份离线实例之间正常切换，原生窗口的外壳节点不变，侧栏原 canvas 已被替换；浏览器对照另观测到全量实例清单与启动器设置重读。切换时延迟返回新外观可稳定观察到人物先消失。修正后同一张画布持续存在，旧外观在等待中不可作为新身份编辑。实窗对照 `client-design-review-d8f144ee/old-window-Jfnv39` 与 `window-Pq8BMZ`；[切换流程](../frontend/tests/verifyModJourney.mjs)不以游戏真的启动或所有渲染卡顿都消失为断言。

## F90 · Windows 工具失败不等于代码检查失败

2026-12-01 至 02 日的项目会话曾把带星号或 Bash 花括号的路径传进 PowerShell。基线 `2ed70b1` 上，在搜索 `NativeInstance` 时直接传 `frontend/src/pages/Native*.tsx` 得到系统错误 123、退出 2；用目录和 `-g 'Native*.tsx'` 找到五个文件、退出 0；同目录搜索不存在的词退出 1 而无报错。不要把这三种结果合并成“工具坏了”。

迁移后的同一工作树里，Serena 能读 TS 符号，查 `world.rs` 却报告只启用了 TypeScript；本机的 rust-analyzer 可执行。显式配置两种语言后，新 MCP 进程从原 Rust 文件读出 WorldPoint、从 TS 文件读出 createTaskObserver；旧进程重新激活同一路径未刷新语言列表。另外，缺前端依赖时浏览器入口曾直接报找不到 vite，依赖就绪后仍缺 Chromium。现在先检查共同启动条件，保留原始错误；[反例测试](../frontend/tests/browserSetup.test.ts)覆盖无效模块与无效可执行路径，不代替业务断言。上述结果针对本仓，不代表其他 MCP 或网络服务可用。

## F91 · 点击按钮返回，不代表异步下载请求已经送达

2026-12-02，项目指定的 Chromium 无头回归中，Java 页面点击「下载并安装」后，[用例](../frontend/tests/native-java.browser.mjs)立即取第一条 `start_download` 记录，得到 undefined，读取 args 时退出。相同工作树在 Edge 上首轮通过。页面在异步调用返回后才显示「已提交 Java 安装」；改为等待该可见回执后再核对请求种类和版本 ID，默认 Chromium 全套通过。此处验证的是页面和模拟 IPC 的约定，不证明实际 JVM 已下载或安装。

## F92 · 鼠标已离窗，但原生回执仍可能落在窗口内侧

在旧版的受控 Edge 边界用例里，2× 像素比例、1000 CSS px 宽的窗口先收到 pointerout，再收到 x=1998 的客户区物理坐标。旧循环把这一个内侧像素误认成已经返回网页，后续没有新的 pointermove 就不再更新。另一个独立问题是每次 IPC 回来后再等 40 ms，持续移动也不可能达到每秒 25 次以上。回归分别检查回执乱序、瞬时失败、前后台及卸载；它们不等同于整窗或游戏的帧率。[边界回归](../frontend/tests/native-pointer.browser.mjs)

## F93 · 下载成功，却在插件管理中找不到

基线 `2ba28c8`：在未识别开服核心的演示服中选择「只下载」，下载库有已校验 JAR 和回执，但服内目录没有它；旧管理页既不显示本机下载，又只按数量提示待安装的新文件。下载进度页也没有对应的控制命令。管理页要分清本机文件、这台服的安装计划和实际服内文件，不能用下载完成冒充安装。离线真窗用旧格式回执从未知核心切到 Paper 夹具，验证准备、按名称查看、撤回和移除本机副本，不运行第三方 JAR。[真窗回归](../scripts/server-extension-manager-window.mjs) · [任务控制](../frontend/tests/native-operator-catalog.browser.mjs)

## F94 · 建服完成不等于选择器已经知道有这台服

在 `399a87a` 的空资料真窗中，原版 1.20.1 已下载并登记，建服任务显示「已创建」和正确的管理入口，但左侧仍是禁用的「尚未接入」。任务页读的是新回执，服务器选择器仍用入页时的旧清单。新版本收到新登记的服务端编号后刷新选项；用户未选服时仍保持未选，不抢走当前页或其他服务器。浏览器夹具检查新选项出现而选择不变，[真窗建服](../scripts/server-creation-task-window.mjs)核对实际登记编号，不以按钮出现代替。

## F95 · 筛选时没有调用 scrollTo，页面仍会跳到顶部

在 `db4d9ee` 的服主资源目录，Edge 受控来源返回 12 张卡片；main 滚动到 160 CSS px 后改为 Spigot，延迟新查询的回执，加载提示替换整张网格使 scrollTop 直接被钳到 0。同一页面聚焦关键词输入后，内框和外层 label 的 outline 均为 solid。用旧数据顶着不换会误点已失效的文件，因此保留的是容器需要的可见高度，而不是旧结果。新建页的相似症状另有原因：切核心走了整页导航。见[受控回归](../frontend/tests/native-operator-catalog.browser.mjs)与[实窗目录检查](../scripts/server-extension-download-window.mjs)。

## F96 · 玩家外观首开时的闪动不是页面重载

在 `efdcd0b` 的 Windows 体验版，使用独立数据目录与新 WebView2 配置。首次从侧栏人物打开衣柜，记录到加载对话框 showModal、加载框 close、另一个真正衣柜 showModal；同一会话第二次直接打开衣柜。两次操作过后文档、首页外壳及侧栏 canvas 都是原对象。玩家工作区随入口带入衣柜界面，不要以独立模态加载框过渡。另在仅移除临时框的候选中观察到一次首个预览 WebGL 上下文创建耗时约 250 ms，且位于 showModal 之前。现在先显示真实衣柜，留出绘制机会后再初始化交互预览；不预建隐藏画布。[冷暖打开与焦点回归](../frontend/tests/player-follow.browser.mjs)

## F97 · 编译器复用读取函数后，服主下载库未刷新

React Compiler 1.0.0 接入服主离线构建后，一次完整浏览器回归中，确认移除下载后没有出现空库提示。旧的读取函数只访问 `ctx`，用额外的 `useCallback` 依赖 `revision` 改变函数身份以触发查询。检查该组件的编译产物发现缓存键只有 `ctx`；另一次单项运行恰好通过，不能据此确认刷新。现在把业务修订直接作为读取请求和结果的身份；同一回归核对移除后确有新查询及可见空状态。这个反例不意味着所有手工记忆化都会被删除。[读取](../frontend/src/suite/catalog/shared.tsx) · [浏览器回归](../frontend/tests/native-operator-catalog.browser.mjs)

## F98 · 声明读取正常不等于服主已经能保存

双端升级候选用独立的 WebView2 配置加载签名套件。扩展页能读取和添加必需 Mod，但点击保存后没有可分享声明：新 React 请求遗漏 `requestId`，而管理器在写文件前按该编号建立操作回执。读取成功或仅对 React 使用 RPC 桩都不能证明写通。调用现在复用既有意图编号生成器，相同草稿及已知基线的重试沿用编号；重新读取后若服务端已改变，不覆盖新版声明。[服主表单](../frontend/src/suite/ServerRules.tsx) · [签名套件到玩家的真窗回归](../scripts/dual-upgrade-window.mjs)

## F99 · 流式解压降低峰值堆，未必同时降低耗时

Windows release 同一个 32 MiB 压缩 DLL，最初直接流式复制时分配峰值从约 64 MiB 降至约 64 KiB，但三次样本约 66–69 ms，旧路径约 45–49 ms。调整读写缓冲后，同负载四对交错样本才同时赢得耗时和峰值，且完整输出摘要相同。[负载、数值与边界](../docs/SHARED-UPGRADE-PLAN.md#本轮交付与停止点2026-12-03)。这不决定所有 ZIP 或设备的最佳缓冲尺寸。

## F100 · 可选封面查询占满了文件传输的首包等待

整合包暂停回归已有实例却在五秒内等不到本地慢速源的部分文件。原导入先等最多五秒的可选 Modrinth 封面，然后才开始传必需文件，两个期限恰好相同；某次网络较快能通过不代表顺序合理。现在先处理文件、保留原内置封面和远程封面兜底，测试用独立回环封面监听器断言首次实际写入先于可选请求，不只延长超时。[导入路径](../crates/ylmcl-app/src/modpack.rs) · [回归](../crates/ylmcl-app/tests/transfer_control.rs)

## F101 · 挂载但隐藏的版本库把行高量成了零

300 项版本库滚到底后打开详情，受控 Edge 中列表仍挂载；隐藏行的 ResizeObserver 把每批真实行量成零，数帧内总高度从约 17,367 px 降到 14,133 px，停留时间稍长就可能返回顶部。保留上一次正行高，没有历史时用估计；可见时继续实测，不关闭虚拟化。[实现](../frontend/src/components/VersionRows.tsx) · [四帧隐藏、返回末行和焦点回归](../frontend/tests/native-versions.browser.mjs)

## F102 · 同一平台标记可以在 Maven 的两个不同位置

实际 GTNH 2.8.4 扁平实例（1.7.10 / Forge 10.13.4.1614），Java 25 x64 在窗口前退出 1。日志报 `Failed to locate library: lwjgl.dll`，classpath 可用平台反而只有 windows/arm64、windows/x86。版本 JSON 声明了正确制品：平台位于三段坐标的 artifact 名（例如 `org.lwjgl:lwjgl-natives-windows:3.3.3`），不是四段 Maven classifier。统一解析后按目标架构选择；独立制品进入 classpath，标准提取型 native 仍按既有规则处理，不能为修一个包而把所有原生库都塞进 classpath。测试保持原版、Forge、Fabric 和 NeoForge 的既有 golden 不变。[两种坐标回归](../crates/ylmcl-core/tests/classpath.rs)

## F103 · 模组包有标题图，不等于版本根目录有 icon.png

同一外部版本池的三个有效实例只有 PCL 内置铁砧标记；实际游戏标题图分别由 CustomMainMenu、PackMenu 和 FancyMenu 选择，且一份在嵌套 game 目录。按格式读取本地声明和已启用的资源；PackMenu 的资源包缩略图不是整合包 Logo。原有自选图、固定位置图和保存的原发行图保持优先。真实 WebView 检查每个文件的实际解码尺寸，未匹配到可信图片时仍使用默认图。[识别及反例](../crates/ylmcl-app/src/version_pools/artwork.rs)

## F104 · 清单识别数不是已启用的 Mod 文件数

2026-12-03，Windows 本机 GTNH 2.8.4 / Minecraft 1.7.10 / Forge：Mod 管理列出 229 个已启用文件，对单首页只写“0 项 Mod”；展开原始数据才看到 unknown_files=229。这不证明玩家没装模组，也不能判定两边游戏相同。新版把未知项与识别数同时放到首屏；三种通路分别处理朋友清单、服主声明和公开下载清单。在同一真实实例复查；该结果不推广到其他整合包。验收现场见本轮 CURRENT。[展示与输入](../frontend/src/components/PlayChecklist.tsx) · [可重现界面检查](../frontend/tests/native-reading.browser.mjs)

## F105 · 重绘排序行会丢掉当前键盘操作对象

2026-12-03，签名服主套件 → 运行 → 工作台设置。未调整的模块顺序第一项“世界 ↑”可点但顺序不变；对第二项按 Enter，条目确实上移，重绘后 document.activeElement 却是 BODY。新版在边界说明不可上移，并在同一逻辑项上恢复焦点；未保存操作不改变其他服务器。[排序所有者](../server-suite-ui/console.js) · [签名套件真窗断言](../scripts/dual-upgrade-window.mjs)

## F106 · 包的项目图、标题字标和主菜单背景不是同一类证据

2026-12-03，同一 Windows 外部版本池中的 GregTech Leisure 关闭了 PackMenu Logo。旧逻辑用背景替代包图标；落幕曲的 FancyMenu 目录里甚至有名叫 logo.png 的联机服务商图片。不要按背景、任意文件名或整个资源包的缩略图猜作者选择。FO 与 GTL 在新窗口分别使用已浏览的 Modrinth、CurseForge 项目图，不据此确认旧安装来源。落幕曲的金色标题字标通过个性化指定，1255×160 以 contain 完整显示；不是按包名特判。不同来源的同名候选在默认来源仍不唯一时不猜。[本地识别](../crates/ylmcl-app/src/version_pools/artwork.rs) · [展示缓存](../frontend/src/lib/projectArtwork.ts) · [十格式有／无图真 JVM 回归](../crates/ylmcl-app/tests/support/pack_launch_matrix.rs)

## F107 · 没有模组 ID 不等于两个文件无法比对

2026-12-04，Windows 同一批既有实例：旧 GTNH 对单记录 0 个模组、229 个未知。共用 JAR 读取器没查根目录 mcmod.info；GTL 的行尾注释被手写 TOML 读取逻辑带进 ID。对单还会将无可用 ID 的文件整个略过，尽管已经读到了内容指纹。新版 GTNH 为 220 个有身份 + 9 个只按内容比，合计 229 个。旧清单已省略的指纹不能反推出；文件相同不证明服务器会放行。[读取](../crates/ylmcl-app/src/mods.rs) · [文件匹配](../crates/ylmcl-app/src/checklist/files.rs) · [独立反例](../crates/ylmcl-app/tests/play_checklist.rs)

## F108 · 服务端插件的第一页能显示，不代表查的是插件目录

2026-12-04，服主插件页使用 Modrinth v2，Paper、全部 MC 版本、空关键词，要求服务端 required/optional。错误的 `project_type:mod` 与 Paper/Spigot/Bukkit 标签取交集，公开来源当时返回 109 项，最后是 LiveChat，准确复现截图；同条件查 `project_type:plugin` 返回 19,951 项。这不是滚动阈值，也不是整个站点只有 109 个插件。CurseForge 的 Bukkit Plugins 为独立 class 5，不接受用 Fabric/Forge 的 modLoaderType 代替核心筛选。签名接口从两来源分别连续读取 11 页、各 132 个不同项目，另验 WorldEdit for Bukkit 文件进入 Paper 的待安装队列。数量会变；不据此保证每份文件支持所有核心或已开服。[分类断言](../crates/ylmcl-app/src/resource_source.rs) · [双源与签名套件验收](../frontend/src-tauri/src/suite_resources.rs)

## F109 · 账号的本地衣柜并非提供方当前穿戴的皮肤

原生外观曾把所有 account 目标映射成微软账号，展示的是本地衣柜；因此 LittleSkin 角色既可能显示 Steve，也会得到微软换肤入口。新版用已登记 UUID 在各自提供方读取材质，区分真实身份和显式预览；同名微软/LittleSkin 的受控界面分别使用两个公开角色的真实 PNG，覆盖其中一位的预览后核对账号列表头像不变。读取失败并不证明账号穿着 Steve。离线玩家另按名字生成 UUID、保存本地皮肤；两个保存的身份在同一隔离实例的测试 JVM 中给出不同用户名与 UUID 且登录类型均为 legacy。未验证远端服务器内的皮肤插件或真实进世界。[提供方读取](../crates/ylmcl-app/src/appearance/provider.rs) · [界面回归](../frontend/tests/native-account-skins.browser.mjs) · [测试 JVM](../crates/ylmcl-app/tests/support/pack_launch_matrix.rs)

## F110 · 衣柜角度数字增加，不代表正脸向右转

2026-12-04，基线 `a4c4f5e` 的 Edge 预览给合成皮肤正脸加像素标记。从正面向右拖 60 CSS px，显示 42°，但画面中的标记从横坐标 201.55 移至 188.08；预览把期望的人物转向直接用作了相机绕行方向。修正只在交互预览的渲染入口换算横向，方向回归读取左右拖拽、两侧按钮和方向键后的实际像素，并检查复位。未改库存式侧栏人物跟随或竖向拖拽。[画面回归](../frontend/tests/player-follow.browser.mjs)

## F111 · 默认实例离线身份不是保存过、可移除的离线账号

账号管理截图同时显示 `Player` 卡片和「已保存 0 个离线身份」。该卡片随实例存在，不由账号索引持有，旧外观把它放在保存账号列表中造成误解。新版把它独立放入启动身份区；保存的离线与在线行使用一致的操作。隔离真窗测试添加两位、移除当前默认一位，核对本机索引中仅保留另一位且默认恢复跟随实例。[账号界面](../frontend/src/components/NativeAccountDialog.tsx)

## F112 · 皮肤像素有缓存，不代表重开后知道该先显示哪一张

旧在线皮肤映射只保存在前端本次运行的 Promise 中，即使已有 PNG，重开仍要等提供方回包才能找到人物皮肤。新版持久化提供方与角色 UUID 对应的最近成功缓存引用。受控浏览器挂起在线皮肤响应，分别验证无缓存时先明确显示同步状态和临时人物、有缓存时先显示真实缓存纹理，联网失败不清空。缓存损坏会按未命中处理，不跨账号猜测；未承诺无缓存时能离线取得实际穿戴。[冷启动回归](../frontend/tests/native-account-skins.browser.mjs)

## F113 · 原版安装器 Java 可选，按钮变灰却由空白名称触发

基线 `82e7901` 中，选中可用版本后，安装表单只显示一个空的名称输入框和示例占位文字；即使没选加载器，也会被名称非空检查挡住，截图中的安装器 Java 不是原因。更新后以版本（含所选加载器时也写入名称）预填，可改名或留空；回归检查真正发出的名字、错误后继续使用冻结请求、加载器失效时仍阻止提交。[安装入口回归](../frontend/tests/native-acquisition.browser.mjs)

## F114 · 可选组件的迟到不应推动原版安装按钮

2026-12-04，在相同 Windows 窗口中打开原版详情，组件目录未返回时能看到「下载并安装」，返回后三行可选加载器把它挤出首屏；这与 F113 的空名称禁用不是同一个问题。旧截图在本机 `lab/history/visual-audit-4952da0b/03a-setup-loading.jpg` 与 `03b-setup-loaded.jpg`。工作台改为桌面分栏、窄窗确认在先，受控回归挂起并放行组件来源，比较[按钮位置](../frontend/tests/native-catalog.browser.mjs)；最终 1.21.1 真窗前后 y 均为 617.30 CSS 像素。不据此保证主动展开高级选项时所有控件位置不变。

## F115 · 加载器查询互相挡住，短选单脱离主题

2026-12-04，旧下载页把 Fabric、Forge、NeoForge 放在同一次 `query_component_catalog`；原生接口等待三路结束才回传。单一路 NeoForge 冷窗样本在打开后约 26.9 秒才有版本，单独探测官方地址出现连接重置、允许的镜像有有效 XML。新版固定三条可展开大类，独立请求、取消与缓存；Maven 尚有允许来源时给当前地址 7 秒探路预算，最后来源仍用原预算，官方专用模式不换源。后续隔离冷窗一次约 7.5 秒，未把两次单样本当作稳定耗时。短选择框的弹层原来仍由系统绘制；新版在 WebView2 支持时统一标准 select 选择器皮肤。长版本使用控件旁的非模态浮层，回车优先精确匹配，不让 `1.21.1` 误选为 `1.21.11`。证据与日志：`lab/history/catalog-picker-20261204/`；[逐路与首屏断言](../frontend/tests/native-catalog.browser.mjs) · [服主键盘、来源回归](../frontend/tests/native-operator-catalog.browser.mjs)。

## F116 · 给原生 select 换皮有系统菜单回退路径

旧版依赖 WebView2 的 `appearance: base-select` 来给系统选择器换皮；不支持时会回到系统菜单，用户服主端「全部来源」截图报告了黑白下拉，但未确认用户当时载入的套件或 WebView2 版本。新版保留原生表单值、禁用状态和 change 事件，把单选的展开内容交由双端共用面板绘制。浏览器另模拟无 Popover API 的环境，隔离窗口验证主题、方向键/Esc、焦点、收起即不可点击及减少动态效果；证据见 [回归](../frontend/tests/native-choice-motion.browser.mjs) 和本机 `lab/history/choice-motion-20261204/window-BuYDwu/`。未审计所有读屏实现。

## F117 · 仅用 CSS :active 会让快点的压感消失，也可能移动命中框

早期宿主主按钮的 `translate: 0 1px` 会改变实际点击框，Playwright 按下读到 y 从 17 到 18；仅依靠 :active 的反馈也可能在同一帧按下、松开时不可见。双端改用同一套文档事件和短暂视觉按压状态，内阴影和图标形变不改变点击框，动作仍按原事件走；取消可立即清除。隔离最终 Windows 窗分别验玩家主按钮和服主分类按压。单独冷窗在首页预热 200 次后再做两批各 1500 次，DOM 528、监听器 284 保持不变，GC 后 JS 已用约 3.88、3.91、3.91 MiB；不代表整个进程工作集不变。回归见 [控件按压](../frontend/tests/native-control-press.browser.mjs)，真窗证据在 `lab/history/control-touch-20261204/`。

## F118 · 同种展开语义有三个箭头实现，选择框没有跟随状态

短选择框原是静态双渐变，所选项弹层已按 `aria-expanded` 开合但箭头不响应；长选择器转 SVG，详情与设置中的 summary 又各自绘制旋转标记。新版共用 [披露样式](../frontend/src/design/disclosure.css)：同一细线几何插值，展开向上、收起向下，不移动控件；返回和进入详情的方向箭头不跟随。浏览器断言真实过渡、键盘和减少动效；隔离 Windows 窗核对截图对应的实例「图标」、服主「加载器」，以及长版本选择。就地菜单朝上还是朝下仍由可用空间决定，与箭头表达的开合状态独立。

## F119 · 深度扫描把测试镜像和归档当成玩家实例

2026-12-04，用户在沿用上版资料的窗口看到同名 GTNH、ATM10、Fabric 及笼统红字。只读核对该资料的 638 条本地登记：16 条属于实际桌面游戏根，622 条指向此前开发生成的测试目录。不是按名称可以安全合并的重复；真实 GTNH 的 JSON 指向单独的 1.7.10 客户端 JAR，文件存在。深度扫描现在仅给出候选，已登记的特定目录通过可撤销的排除规则隐藏；版本问题按原因显示。隔离副本真实计数 638→16，实例文件总散列前后相同。证据：`lab/history/version-discovery-20261204/window-nEy8qt/`，没有修改原资料。

用户的 `rd-132211` 是独立的资料分流问题：轻量动效版的服主独立体验资料中确有成功回执、已登记的 Mojang 实例及客户端 JAR；它不属于上述体验目录。Java 8 是另一项下载，确认时仍在下载。没有停止窗口、迁移游戏或重下原版。

## F120 · Java 的单源慢路与厂商 API 的近似大小

2026-12-04，Java 8 的同一 Temurin ZIP 绕过启动器直请求 GitHub Release 时只得约 12–33 KiB/s，旧任务的在途文件仍增长。清华、中科大、南阳理工三个地址随后全量下载均得到同一份 40,149,424 字节的文件，并匹配 Adoptium 的 SHA-256。Zulu 是另一发行包：其该次官方 API 的大小比 HTTP 实体多 47 字节，后者完整 SHA-256 仍匹配 Azul 元数据。测路时确认实际字节数，但不放宽 SHA-256、架构与 JVM 探测。仅为本机与该版本的测速证据，未推广到所有地区。日志：`lab/diagnostics/runs/20261204-java-sources/`。

## F121 · 工作区的通过不代表局部暂存后的提交可构建

独立树检出深扫提交后的 HEAD 复现 `version_pools.rs` 未闭合分隔符和 `NativeVersionLibrary.tsx` 的 TS 语法错误；主树未暂存的更正掩盖了问题。只移动错位代码，不把同期封面变更并入修复。用独立树验证 17 项扫描回归、真实 JVM 启动矩阵和版本库浏览器操作。独立检出与工作区分别报结果，不把只通过后者的内容当成已验收的提交。

## F122 · 存储已提交不保证任务历史已收到成功事件

在 `main@2a294b9` 与下载候选 `ffdbd52` 的集成基线上，受管安装的子进程在事务写下 Committed 后立即退出；重开 AppService，实测任务为 RequiresResume，预期 Succeeded。反例不是“目录里有 JAR 就算成功”：在 marker 已替换而提交决定未落盘时，同一场景必须回滚并允许显式继续。改为提前持久绑定本次执行的修订，核对事务及不可变凭据。参见[跨层故障回归](../crates/ylmcl-app/tests/support/task_commit_boundary.rs)。不把这项恢复推广到无修订凭据的外部目录或任意 JVM 副作用。

## F123 · 独立 Cargo 工作区的 fmt --all 会格式化本机路径依赖

在 GPUI 候选目录执行 `cargo fmt --all`，即使清单有独立 `[workspace]`，Rust 1.100.0 的 cargo-fmt 仍格式化了仓内若干应用和下载依赖，包含未提交源码。限定包使用 `cargo fmt -p ylmcl-gpui`；共享宿主只格式化其自有模块。本次按接手时的 Git 状态、文件时间、HEAD 和已有合并验收树的原件，在各原件重新格式化的输出与现场完全匹配后才还原。恢复清单、原件来源及散列在 `lab/diagnostics/runs/gpui-native-pilot/fmt-proof*.json`。不要用全树 checkout/reset 替代核对。

## F124 · 后台 WebView 的合成鼠标事件不能证明人物跟随

在 Windows 真窗做 GPUI 与旧版对照时，CDP 的三次鼠标移动都完成了，但旧版的三张人物截图实际上相同；页面没有取得实际输入焦点。将隔离测试窗口置前、核对前台 HWND、以对应 DPI 的客户区坐标移动系统指针后，每组画面发生预期变化。该条件下 150% DPI 的三组新旧剪影交并比分别为 0.9973、0.9948、0.9982。减少动态时另在原生窗口观察到三组人物像素无差异。证据：本机 `lab/diagnostics/runs/gpui-native-pilot/avatar/`。不能将裁图边缘/悬停框当成人物，也不能用单个姿态代替整个窗口的视觉验收。

## F125 · Windows 离开窗口的消息不等于 GPUI 的 MouseExitEvent

在 GPUI Kit 0.12 / Windows 上，应用仍是前台时将指针分别移到窗口左右两侧，初版原生侧栏人物的两张裁图完全相同。该版本平台的 WM_MOUSELEAVE 只改变窗口 hover 状态并触发刷新，并不向元素派发 MouseExitEvent。修正从这次刷新接管窗外跟随，继续复用宿主的可见、非最小化且前台 HWND 复核；回到窗口由真实事件接管。不安装全局钩子，不保存坐标。920×640 逻辑像素的真窗复测两侧人物区域 9,156 像素发生变化，证据在 `lab/diagnostics/runs/gpui-native-pilot/avatar/gestures.json` 及对应 PNG。

## F126 · 标准错误管道断开会把可恢复的下载变成安装 panic

原生窗口中的 Fabric 1.21.1 安装第一次因来源冷却未提交，保留失败任务；重开后重试同一任务，第 2 次执行回执则是 `failed printing to stderr: 管道正在被关闭。 (os error 232)`，不是上次的网络错误。共享下载器的冷却公告用 `eprintln!`，它在继承的 stderr 管道失去读端时可以 panic。针对这条路径的回环测试先通过 stdin 握手确保父进程已关闭 stderr 读端，再触发冷却公告：旧实现只有正常管道通过；改为可丢弃的控制台输出后，断管道也能从健康来源完成 SHA-1 校验，所有来源冷却时仍报告真实失败、不发布文件。诊断输出不是事务回执。见 `crates/ylmcl-download/tests/download.rs` 的 `closed_diagnostic_pipe_preserves_verified_transfer`；实物与前后测试日志在本机 `lab/diagnostics/runs/gpui-native-pilot/operator/`。

## F127 · 下拉菜单收起不代表鼠标已经提交选择

Windows 原生工作台 `671d513`，从玩家首页进入模组目录，点“来源”，再用鼠标点 Modrinth。弹层收起但值仍是“全部”，两个来源的结果仍混在一起。Windows Computer Use 实际点击和按真实命中区域投递的按下/抬起均能复现；插桩见到 list blur，未见 List confirm。按 Enter 成功不覆盖这个分支。

非聚焦的选项在鼠标按下时意外让列表失焦，弹层早于抬起关闭。选项保留默认焦点不变，仍由既有 List 在 click 确认；不要改成按下就提交，不要取消整层的失焦和 Esc 行为。回归须读回原生 combo 值、单独测 Enter 精确匹配/Esc 不提交与还焦，并跑使用同一控件的游戏与服务器选择。测试应等输入框实际显示完整查询；列表里本来就有同名选项，不表示输入已到。

## F128 · 操作已通过、窗口也已关闭，不代表正常退出

Windows GPUI 工作树的双服真窗回归完成了开服、发指令、交班、保存停服与重开断言，但 `operator-input-verified.log` 在关闭阶段两次写入 AccessKit Windows 0.35.2 的 `client_top_left` / `ClientToScreen` 无效 HWND panic。旧脚本只看 WaitForExit，假报整体成功。现在同时检查进程退出码和异步收集的 stderr，将 panic 作为失败。**没有禁用无障碍，没有将异常吞掉，也没有给产品根因签修复。** 同一产品改动的干净构建、同样的隔离双服和严格门槛再跑一次未再出现；不能把这次结果外推为长期稳定。保留操作系统版本、工件、正常退出和仍持有 UIA 元素的读屏客户端条件，后续须覆盖正常关闭、为游戏释放窗口和重新创建。

## F129 · Windows JVM 能运行，但重定向的 java.home 被按错误编码读取

在全新隔离目录复制 Microsoft Java 25 至中文文件夹，`添加 Java` 和版本探测成功，预览、取消正常；真正确认删除时独立运行库身份校验拒绝。这一份样本只含标准的 bin/conf/legal/lib/release，源 JVM 没有改动。原始 `-XshowSettings:properties` 重定向输出中的“一次性运行库”是本机代码页字节，UTF-8 解码后路径已变。仅对 Windows 短命探测 JVM 指定 UTF-8 文件和标准错误流编码属性，重新观察 java.home 后，原有目录核验通过，实际只删除了新的 QA 副本。未降低重解析点、目录结构、确认根、运行中租约或源身份检查，游戏和服务端 JVM 参数不变。来源自带额外未识别文件的运行库仍可能被独立安全规则拒绝；不能靠去掉该规则解决编码问题。

## F130 · 签名管理器各操作的 intent 格式不是普通 UUID 字符串

Windows 原生壳调用 `createWorldPoint`，服务端已停、名称为合法短文本，仍回“回退点名称或编号无效”。维护命令此前接受带连字符的 UUID，不能据此外推到世界捕获。世界回退点的 activity 协议要求 32 位 hex；旧前端使用 16 随机字节的连续小写十六进制表示。原生壳改用相同表示，续接未完成任务仍采用管理器原 requestId，未改签名服务、校验条件或世界存储格式。隔离服真窗随后成功取点、取消回退后标记不变、确认后标记恢复且 server.properties 哈希不变。

## F131 · 自动化元素可见不代表它在裁剪后的视窗内

144 DPI 真窗口里，「我的服务器」已登记一台服，再识别另一个同级目录：回执和名称正确，但预览末尾的确认按钮超出内容视窗。UIA 仍返回非空边界并报告可用；向该坐标点下并未登记。将确认操作放到与识别结果同一行，不让它沉在说明文字之后。复验实际选中两份目录、先取消、再提交，核对了签名管理器中两个不同的登记编号，不用截图或 Invoke 返回代替登记。测试同时按所需操作模式寻址（例如 Invoke 与 Edit 不能只按同名文本），保留前台及退出检查。

## F132 · GPUI 无头交互测试不能等待外部 Tokio 线程直接唤醒测试调度器

GPUI Pre 0.3.15 / Kit 0.12.0 的 Windows 无头 ZIP 流程中，保存选择器已经给出临时路径、归档引擎也确实执行。同一流程有时通过，有时报 `Detected activity on thread ... tokio-rt-worker ... Your test is not deterministic`；等待 Tokio JoinHandle 时，从其它线程唤醒了 GPUI 的确定性测试调度器。延长超时或反复重跑不能排除这种竞态。实例设置和导出改用 [本机文件任务执行边界](../desktop-gpui/src/file_work.rs)：产品仍走 Tokio 阻塞工人，无头测试把相同实际夹具 I/O 交给 GPUI 的测试后台调度器。窗口状态、保存确认和文件都真实核对，不用假的归档/保存回执，也不声称此测试模拟过宿主前台、系统输入或 GPU 调度。

## F133 · 从实体回调重入导航读取，或只绘制而未推进下一帧

300 行原生实例库上，详情内点击返回会同步更新外壳，而历史恢复还要读取仍在更新的详情实体，触发 `cannot read ... Manage while it is already being updated`。用现有 `navigation::after_event` 先退出详情回调再导航。另一个独立问题：无头测试的 `render_frame` 只重绘，不执行平台下一帧回调；看到原行重现不能证明焦点已恢复。测试显式推进 `simulate_next_frame`，在真实返回路径上分开断言原行、行内位置和焦点，不睡眠绕过问题。[回归](../desktop-gpui/src/player/library/tests.rs)

## F134 · Windows 启动脚本要实际经过 cmd 与 JVM 两道边界

隔离目录和可执行文件名含中文、`%`、`!`、`&`、`^`。旧格式把 UTF-8 路径直接写在命令上，在 CP 437 下解析出不同文件名；“文件读回 UTF-8 正确”不能证明 `cmd` 会正确解释它。另一个独立的测试问题是把解释器路径拼成 `C:\Windows\System32/cmd.exe`，在本机连批处理的首行都未执行；用分段 `join` 得到系统路径后才验证到实际脚本。新导出器在解析非 ASCII 字面量时短暂切换代码页并恢复，实际从原生二进制等到夹具 JVM 退出码；证据不外推为真实游戏进入世界。[真实脚本回归](../desktop-gpui/tests/launch_script.rs)

## F135 · 启动回执不能证明进程仍在运行

复现条件：留在「已启动」的会话记录，其进程已退出但监控尚未写回；旧 UI 读到 `started` 即显示运行中，即使 `process_alive=false`。另一个独立反例是一次会话查询失败让旧页永久停在上次结果，直到切换页面。后端将已观察到的退出与实际回执分开，两个前端改以存活事实为准，未知不等于运行中或成功；旧页断开后自动重查。Windows 隔离子进程真实退出码为 259 时，使用 [进程句柄的信号](https://learn.microsoft.com/en-us/windows/win32/procthread/terminating-a-process)区别于 `STILL_ACTIVE`。证据见 [共享引擎测试](../crates/ylmcl-app/src/runtime.rs) 与 [旧版浏览器回归](../frontend/tests/native-versions.browser.mjs)。这些是已复现的缺陷，不足以确定朋友设备当时走了哪条分支。
