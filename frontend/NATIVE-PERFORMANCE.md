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
& '<profile>\Documents\deepseek-harness\default-workspace\ylmcl-rust\frontend\scripts\record-native-cpu.ps1' -LauncherPid 33340 -Seconds 20
```

输出位于仓库忽略的 `target/m1-final-cli/cpu-traces/<唯一ID>/`，含候选散列、PID/创建时间、录制结果及 `cpu.etl`。CPU ETW含系统范围的进程、线程和模块元数据；原始ETL只保存在本地，不上传或提交。录制会引入开销，不用于空闲1%预算或交互启动时间认证。分析时只汇总启动器及其WebView进程树的栈；其他进程的诊断信息不写入公开日志。

依据：[Microsoft WebView2性能诊断](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/performance) 建议先区分进程、用简单内容对照并通过ETW确认热点；本文实际结果以上述本机文件为准。

补充验证：非管理员实际调用脚本按预期在录制前拒绝（Non-admin guard: PASS），没有开启WPR。此结果不替代管理员录制成功验证。

## 2026-11-01 最终收口记录

最新固定候选、启动三次测量、CPU预算失败、构建门与插件授权门统一见[M1-FINAL-2026-11-01](M1-FINAL-2026-11-01.md)。最终候选0ca31b7e/8be174d6不可复用中间b881的低CPU通过结果。初始三轮3.2780%单核中位未达1%；后续已完成固定终版真实世界与重开链，授权恢复后补直接原生完整安装资源测量。最终报告区分工具接入、早期/长期静置与安静状态样本，保留失败和环境缺口。

启动测点仅显式`--startup-metrics=<绝对新文件>`开启，普通运行无监听/文件/帧循环；两帧后的真实实例视图就绪信号与业务成功独立。测量脚本打印信息后等待窗口退出以保留命令行测试生命周期；基准进程的强制回收不计正常关闭证据。CPU缺失计数的运行保存incomplete详情、不能认证。管理员CPU录制已用PowerShell7成功；Windows PowerShell的执行策略未修改。


最终补充：应用授权已恢复，完成本人原生实例校验和独立空目录完整安装的资源采样。完整窗口181.192s，工作集峰519.30MiB、私有提交峰415.20MiB（缓存复用，部分含UI Automation）。停止界面读取并重置工具会话后，30秒稳定+190.857秒安静CPU为1.9484%单核，仍FAIL；保留所有前期失败，不以长期静置低样本或实验开关转为PASS。完整结论及原始证据索引见最终报告§9/§10。
