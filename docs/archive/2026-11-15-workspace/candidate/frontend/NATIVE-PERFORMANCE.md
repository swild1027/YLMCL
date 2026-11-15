# 原生候选绑定与资源采样

状态：采样工具已准备；脚本/计量回归不等于性能验收。工具不启动或操作窗口，不安装依赖，不读取进程命令行。

## 绑定生产源码

在仓库根目录运行：

```powershell
node frontend/scripts/candidate-fingerprint.mjs target/m1-final-cli/candidate-before.json
# 在同一工作树执行已锁定的测试/构建。
node frontend/scripts/candidate-fingerprint.mjs target/m1-final-cli/candidate-after.json
```

两份 `production_sha256` 相同，才可把该区间的检查归到同一生产候选；否则检查 `files` 的路径/散列差异并重跑受影响检查。它覆盖 Git 中跟踪及未跟踪、未被忽略的业务/契约/前端源码、静态资源、构建配置和双 Cargo 锁。不会读取 `.env`、测试实例、构建目录或 WebView profile。包含删除项；遇到生产符号链接明确失败，不静默越界跟随。

这是源码绑定，不证明编译可重复。构建 mode、工具链/环境、最终 exe SHA-256 仍单独记录。它不证明工作区文件已提交，也不能把旧产物的 GUI 证据自动迁到新产物。

## 附加用户已打开的窗口

仅在有意进行实测时，由操作者启动固定 release 产物，记下其 PID。不要用浏览器预览或 sampler 启动窗口。保持页面不交互，记录其他系统负载。工具需要 PowerShell 能读取 CIM 进程与计数器；权限失败会报错，不能记为零占用。

```powershell
node frontend/scripts/measure-native.mjs --pid 12345 --idle 30 --seconds 60 --output target/m1-final-cli/idle-1.json
```

至少独立采样 3 次，保留原始 JSON 后比较中位数。长任务可附加同一进程另外采样，注明任务阶段/数据与缓存情况；不要把它记作空闲样本。本工具不测冷/暖启动耗时，也不检测窗口是否可交互。

## 计量口径

- UI 只计根 YLMCL 与其 `msedgewebview2.exe` 后代。游戏 Java、游戏启动的其他进程、无关 WebView 均排除。
- 以 PID 和创建时间匹配 CPU 累积计数；防止 PID 复用。分母用实测单调时间，不假定 PowerShell 启动/查询恰好每秒一次。
- `singleCorePercent`：总 CPU 秒 / 实际秒 × 100。`machinePercent` 再除以逻辑处理器数。ROADMAP 的 1% 单逻辑核预算比较前者，不能拿整机百分比直接宣布达标。
- 工作集求和会重复计算共享页。`privateBytes` 是私有提交量，不能称为物理内存。保留均值和峰值，不把一次样本当作长期上限证明。
- 未看到 WebView、根退出/被复用、采样时间不足、进程新增/退出丢失区间 CPU 时，`status=incomplete`，不输出预算通过结论。新出现和退出进程的短区间 CPU 仍无法由快照精确还原。
- 至少30秒等待及60秒完整测量才设置 `budgetSampleEligible`；短时冒烟的 `belowCpuBudget=null`。预算比较只针对这次样本，不代表受控环境或 M1 发布认证。另机/干净 Windows、终版游戏全链、启动耗时和长任务资源上限仍单独验收。

来源：[Win32_Process 的父进程与创建时间](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-process)、[.NET TotalProcessorTime](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.totalprocessortime)、[WorkingSet64](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.workingset64)、[PrivateMemorySize64](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.privatememorysize64)。CIM 与计数器创建时间不一致时拒绝使用该计数，不能把权限失败或 PID 复用当作零。

当前会话遵守用户“不用电脑操作”的要求。没有现存 YLMCL 或进程权限时，只报告工具/回归结果，真实采样保留待验，不自动弹出窗口。

## 2026-10-30 本轮命令行记录

- Git HEAD 为 `26309df` 加当前完整工作树，未把 HEAD 当作全部候选。127 个生产文件在前端/原生测试及构建前后指纹均为 `1718016ff79b4c667f320484ec4c44072780bfdfcaa350489c10d8c738eaf653`。详细清单在 `target/m1-final-cli/candidate-{before,after-tests,after-build}.json`。
- 前端回归：57 passed / 0 failed / 0 skipped。最后修改工具后的计量/路径回归：5 passed / 0 failed / 0 skipped。native 生产构建 exit0；独立壳 `cargo test --lib --offline --locked`：3 passed / 0 failed / 0 ignored。
- `cargo build --manifest-path frontend/src-tauri/Cargo.toml --release --features custom-protocol --offline --locked`：exit0，2m48s。本轮 exe SHA-256：`0c414226280cce5bcfd6277da757d70e7b448cb977f9674b34fae790912c6715`。该产物未启动，不能迁用先前其他散列的 GUI 全链结论。绑定文件为 `target/m1-final-cli/artifact.json`。
- 只读附加已经存在的 PID60500，`ylmcl-m1.exe`，散列 `3b9a603cfdf38640b4e136c7c9e062e6ee0c889446f47a442bf917e3efb60203`。没有启动/操作/关闭它。冒烟实际7.025秒、3个快照，每次含启动器和6个WebView，无进程身份变更。原始结果为 `target/m1-final-cli/sampler-smoke.json`。
- 该短样本观察值：单逻辑核0.2224%，整机0.00695%（32逻辑处理器）；工作集样本均值约461.44 MiB，私有提交量约694.98 MiB。它是旧产物、非受控场景，且无30秒等待/60秒测量；`budgetSampleEligible=false`、`belowCpuBudget=null`，不作为终版性能达标结论。
- 当前候选完整GUI链、冷/暖启动时间、三次正式空闲采样、长任务资源上限、另机/干净Windows仍待验。根Rust全量与独立业务质量复核不由本轮重复认证。新工具不进入应用运行依赖，不改变产品页面或业务状态。

## 2026-10-31 浏览器 CPU 诊断（固定 f815 候选）

本节绑定 `f8156e1c34274dd0b35070fe9f1aa9f381583652ab0ffaee7087571ef2b14ce6`，不是最新工作树的性能认证。实例、世界和缓存均保留。

- PID33340、同 data 与 `webview-fresh`，资源静态占位页在无游戏/安装任务时仍占单核约20.36%（16.88秒短样本）。该页面没有实例/会话轮询，见 `target/m1-final-cli/manual-KAZPuo/cpu-static-route.json`。
- 固定同一进程树，前后各读一次计数器，中途等待30秒：单核21.10%，其中宿主2.03125 CPU秒、浏览器4.0625 CPU秒；没有进程身份变化。见 `cpu-no-poll-control.json`。原采样器频繁枚举不是足够解释。
- .NET线程CPU计量只识别到多个热点线程；读取线程描述无权限，不能声称取得调用栈。`wpr -start CPU -filemode` 失败：`0xc5585011 / Failed to enable the policy to profile system performance`；随后 `wpr -status` 显示未在录制。没有改系统策略或抢占其他录制。
- WebView浏览器先前发现加载搜狗模块，但尚无输入法切换对照或栈证据，不能认定根因。当前等待窗口的ENG/US对照反馈；不自动卸载/结束输入法或改系统配置。

### 需要管理员权限时取得短 CPU 栈证据

新增 [record-native-cpu.ps1](scripts/record-native-cpu.ps1) 只附加已存在的YLMCL PID，默认20秒；不会启动/关闭窗口、自行提权或改策略。它使用唯一WPR实例名，只停止自己成功开启的录制，不执行全局cancel。脚本的PowerShell AST语法检查已通过；权限阻挡下尚无成功ETL，不能写成录制验证通过。

如需此路线，在管理员PowerShell中执行（先确认实际PID，以下为本次33340）：

```powershell
& 'frontend\scripts\record-native-cpu.ps1' -LauncherPid <实际PID> -Seconds 20
```

输出位于仓库忽略的 `target/m1-final-cli/cpu-traces/<唯一ID>/`，含候选散列、PID/创建时间、录制结果及 `cpu.etl`。CPU ETW含系统范围的进程、线程和模块元数据；原始ETL只保存在本地，不上传或提交。录制会引入开销，不用于空闲1%预算或交互启动时间认证。分析时只汇总启动器及其WebView进程树的栈；其他进程的诊断信息不写入公开日志。

依据：[Microsoft WebView2性能诊断](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/performance) 建议先区分进程、用简单内容对照并通过ETW确认热点；本文实际结果以上述本机文件为准。

补充验证：非管理员实际调用脚本按预期在录制前拒绝（Non-admin guard: PASS），没有开启WPR。此结果不替代管理员录制成功验证。

## 2026-11-01 最终收口记录

最新固定候选、启动三次测量、CPU预算失败、构建门与插件授权门统一见[M1-FINAL-2026-11-01](../docs/archive/frontend/M1-FINAL-2026-11-01.md)。最终候选0ca31b7e/8be174d6不可复用中间b881的低CPU通过结果。初始三轮3.2780%单核中位未达1%；后续已完成固定终版真实世界与重开链，授权恢复后补直接原生完整安装资源测量。最终报告区分工具接入、早期/长期静置与安静状态样本，保留失败和环境缺口。

启动测点仅显式`--startup-metrics=<绝对新文件>`开启，普通运行无监听/文件/帧循环；两帧后的真实实例视图就绪信号与业务成功独立。测量脚本打印信息后等待窗口退出以保留命令行测试生命周期；基准进程的强制回收不计正常关闭证据。CPU缺失计数的运行保存incomplete详情、不能认证。管理员CPU录制已用PowerShell7成功；Windows PowerShell的执行策略未修改。


最终补充：应用授权已恢复，完成本人原生实例校验和独立空目录完整安装的资源采样。完整窗口181.192s，工作集峰519.30MiB、私有提交峰415.20MiB（缓存复用，部分含UI Automation）。停止界面读取并重置工具会话后，30秒稳定+190.857秒安静CPU为1.9484%单核，仍FAIL；保留所有前期失败，不以长期静置低样本或实验开关转为PASS。完整结论及原始证据索引见最终报告§9/§10。

## 2026-11-03 M3 W0 R2 原生基线（gpt-executor）

性质：本轮只建立当前候选的启动与空闲资源基线，不关闭 R2 发布门，不替代真实账号、安装、游戏或干净 Windows 验收。

### 候选与环境

- 源码候选：HEAD `7d91b66` 加共享工作树；构建前后 `production_sha256` 均为 `b72e61f6a0ede16250e6798caff77c7e726addd751031816e8f0c7ee99c5f1c6`（142 个生产文件，一致）。
- release：`frontend/src-tauri/target/release/ylmcl-desktop.exe`，SHA-256 `739a9f6e8bde08dd174460d4fd162703eb36e3f1e6b008cf84231fdbc4163034`，构建时间 `2026-11-03T11:12:52Z`；native 前端 1642 modules；Rust 1.99.1、Node 24.22.1。
- 环境：AMD Ryzen 9 9955HX3D / 32 逻辑处理器 / Windows 11 家庭版中文 / WebView2 156.0.4314.58；采样期间 GamePP 9 个进程保持运行，未关闭第三方程序、未改系统设置。
- 完整性：工作区内 exe 文件标签 RID 4096（Low），直接从工作区启动 6 次均在首屏前退出 `-1073741819`（0xC0000005）且无 startup metrics；按既有 `stage-native` 口径把相同字节暂存到 `%LOCALAPPDATA%\YLMCL\dev-builds\739a…\`，暂存文件无 Low 标签，运行时实测 RID 8192（Medium）。以下启动与 CPU 数据均来自该暂存路径，源文件散列未变。

### 启动

以 `--startup-metrics` 记录从 `Start-Process` 前 UTC 毫秒到 `instances-first-paint`：

| 场景 | 三次结果（ms） | 中位数（ms） |
| --- | --- | --- |
| 新 WebView profile + 新 data | 1224 / 1217 / 1131 | 1217 |
| 同 profile/data 暖启动 | 1181 / 1143 / 1105 | 1143 |
| 三次独立启动（同 profile/data） | 987 / 1093 / 1010 | 1010 |

均低于 3 秒预算。OS 文件/运行时缓存未清空，不能称 OS 冷启动认证；该测点是实例页首屏就绪，不等于控件、安装或业务验收。

### 空闲 CPU 与内存

单逻辑核预算比较 1%；每次等待 30 秒后连续采样约 60 秒，只计根 YLMCL 与其 `msedgewebview2.exe` 后代：

| 口径 | 三次结果（% 单逻辑核） | 中位数（%） | 结果 |
| --- | --- | --- | --- |
| 同一进程连续三次 | 0.5713 / 0.1779 / 0.1041 | 0.1779 | 三次均 ≤1% |
| 三次独立启动各一次 | 0.2805 / 0.5677 / 0.1560 | 0.2805 | 三次均 ≤1% |

样本时长 60.02–61.49s，`sampleCount` 39–40，`unmatchedProcesses=0`、`disappearedProcesses=0`、每样本均含 WebView。整机归一化 0.0033–0.0177%。工作集均值约 457–515 MiB、峰值最高 517.09 MiB；私有提交均值约 479–519 MiB、峰值最高 520.15 MiB。未定义内存绝对预算，不宣称内存门通过。

这组数据来自空实例/账号数据目录，不等于带账号刷新、安装任务、长时间运行或真实游戏后的 CPU 认证；1% 结果只针对本次采样口径。

### 黑屏与边界

- 暂存路径下共 10 次启动（6 次分组启动、3 次独立轮次、1 次空闲采样启动）均到达首屏就绪并保持进程/窗口，本轮未复现历史黑屏。
- 未做截图/交互读取，不能由首屏信号宣称视觉或输入通过；没有建立新的黑屏修复结论。
- 不关闭 R2 门：仍缺 OS 冷缓存口径、受控负载、账号/安装/游戏后长时资源、干净 Windows 与第二用户证据。

原始证据在 `frontend/test-results/r2-baseline/20261103T110913Z/`（本地忽略）：`candidate-{before,after}.json`、`startup-*.json`、`startup-summary*.json`、`cpu-*.json`、`rounds-summary.json`、`idle-summary.json`、`staged-artifact.json`、`environment.json`。工作区 Low 启动的 6 次失败保留在 `startup-summary-workspace-low.json`，不并入基线。

## 2026-11-04 W5 原生候选与真实实例展示（gpt-executor）

性质：W5 可做的前端发布证据。绑定当前 W4 候选，补充真实 Forge/NeoForge/FO 实例的只读展示、启动与空闲基线；不关闭 R2/R3，也不代替游戏内、干净 Windows 或第二用户验收。

### 候选与环境

- release：`frontend/src-tauri/target/release/ylmcl-desktop.exe`，SHA-256 `e9b7ba44aad65e0244226cba5de912f1636ac66032560788508d1b121684dba1`，13,624,320 bytes；暂存到 `%LOCALAPPDATA%\YLMCL\dev-builds\e9b7ba44…` 后运行时 RID 8192。
- 源码候选：`production_sha256=1d59739428a7d503b337bbb9bb01d7068323eccbba4e1e94c8eaaea8fc541a75`（152 个生产文件）；性能采样前后一致。
- 环境：AMD Ryzen 9 9955HX3D / 32 逻辑处理器 / Windows 11 家庭版 中文版 / WebView2 156.0.4314.58；其他用户程序保持运行。

### 启动

| 场景 | 三次结果（ms） | 中位数（ms） |
| --- | --- | --- |
| 新 WebView profile + 新 data | 1199 / 1253 / 1228 | 1228 |
| 同 profile/data 暖启动 | 1154 / 1259 / 1207 | 1207 |

测点为实例页首屏就绪；OS 文件/运行时缓存未清空，不能称 OS 冷缓存认证。

### 空闲 CPU 与内存

每次等待 30 秒后连续采样约 60 秒，只计根 YLMCL 与其 `msedgewebview2.exe` 后代：

| 样本 | 单逻辑核（%） | 整机（%） | 工作集均值 MiB | 私有提交均值 MiB | 预算 |
| --- | --- | --- | --- | --- | --- |
| 1 | 0.5383 | 0.0168 | 494.1 | 496.2 | eligible / below |
| 2 | 0.6674 | 0.0209 | 482.9 | 494.2 | eligible / below |
| 3 | 0.3827 | 0.0120 | 486.8 | 498.7 | eligible / below |
| 中位数 | 0.5383 | — | — | — | 三次均 ≤1% |

样本 60.87–61.24s、41 个快照；`unmatchedProcesses=0`、`disappearedProcesses=0`、每样本均含 WebView。数据目录为空实例/账号目录，不代表安装、账号刷新或游戏后资源。

### 真实实例展示（只读）

- `target/m3-e2e/data`（原目录只读）：列表显示 `m3-1201`（`forge 47.2.0`，修订 3）、`m3-1211`（`neoforge 21.1.265`，修订 2）、`m3-189`（`1.8.9`，修订 1），均为“后端检测到安装标记”；四份 instance/launcher 散列前后不变。
- `target/m4-e2e/data`（原目录只读）：列表显示 `FO 5.4.1`（`fabric 0.14.23（mrpack）`，修订 1，来源 `local/mrpack-3be3b915…`）；instance/launcher 散列前后不变。
- 只验证列表/详情与安装标记；未启动游戏、未进入世界、未导入新包。

### 证据与未关闭项

原始证据在 `frontend/test-results/r2-w5/20261104T063006Z/`（本地忽略）：`candidate-{before,after}.json`、`startup-cold-*/startup.json`、`startup-warm-*/startup.json`、`idle*/cpu.json`、`real-instances/*.png`、`rounds-summary.json`。

R2/R3 仍开放：OS 冷缓存口径、受控负载、账号/安装/游戏后长时资源、干净 Windows 与第二用户 DPAPI 均无本轮证据；真实 Forge/NeoForge/FO 的标题/世界/重开需用户授权后实测。
