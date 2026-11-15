# 原生候选绑定与资源采样

状态：采样工具已准备；脚本/计量回归不等于性能验收。工具不启动或操作窗口，不安装依赖，不读取进程命令行。

## 绑定生产源码

在仓库根目录运行：

```powershell
node frontend/scripts/candidate-fingerprint.mjs target/performance/candidate-before.json
# 在同一工作树执行已锁定的测试/构建。
node frontend/scripts/candidate-fingerprint.mjs target/performance/candidate-after.json
```

两份 `production_sha256` 相同，才可把该区间的检查归到同一生产候选；否则检查 `files` 的路径/散列差异并重跑受影响检查。它覆盖 Git 中跟踪及未跟踪、未被忽略的业务/契约/前端源码、静态资源、构建配置和双 Cargo 锁。不会读取 `.env`、测试实例、构建目录或 WebView profile。包含删除项；遇到生产符号链接明确失败，不静默越界跟随。

这是源码绑定，不证明编译可重复。构建 mode、工具链/环境、最终 exe SHA-256 仍单独记录。它不证明工作区文件已提交，也不能把旧产物的 GUI 证据自动迁到新产物。

## 附加用户已打开的窗口

仅在有意进行实测时，由操作者启动固定 release 产物，记下其 PID。不要用浏览器预览或 sampler 启动窗口。保持页面不交互，记录其他系统负载。工具需要 PowerShell 能读取 CIM 进程与计数器；权限失败会报错，不能记为零占用。

```powershell
node frontend/scripts/measure-native.mjs --pid 12345 --idle 30 --seconds 60 --output target/performance/idle-1.json
```

至少独立采样 3 次，保留原始 JSON 后比较中位数。长任务可附加同一进程另外采样，注明任务阶段/数据与缓存情况；不要把它记作空闲样本。本工具不测冷/暖启动耗时，也不检测窗口是否可交互。

## 计量口径

- UI 只计根 YLMCL 与其 `msedgewebview2.exe` 后代。游戏 Java、游戏启动的其他进程、无关 WebView 均排除。
- 以 PID 和创建时间匹配 CPU 累积计数；防止 PID 复用。分母用实测单调时间，不假定 PowerShell 启动/查询恰好每秒一次。
- `singleCorePercent`：总 CPU 秒 / 实际秒 × 100。`machinePercent` 再除以逻辑处理器数。测量任务明确指定的单逻辑核预算比较前者，不能拿整机百分比直接宣布达标。
- 工作集求和会重复计算共享页。`privateBytes` 是私有提交量，不能称为物理内存。保留均值和峰值，不把一次样本当作长期上限证明。
- 未看到 WebView、根退出/被复用、采样时间不足、进程新增/退出丢失区间 CPU 时，`status=incomplete`，不输出预算通过结论。新出现和退出进程的短区间 CPU 仍无法由快照精确还原。
- 至少30秒等待及60秒完整测量才设置 `budgetSampleEligible`；短时冒烟的 `belowCpuBudget=null`。预算比较只针对这次样本，不代表受控环境或 M1 发布认证。另机/干净 Windows、终版游戏全链、启动耗时和长任务资源上限仍单独验收。

来源：[Win32_Process 的父进程与创建时间](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-process)、[.NET TotalProcessorTime](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.totalprocessortime)、[WorkingSet64](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.workingset64)、[PrivateMemorySize64](https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.process.privatememorysize64)。CIM 与计数器创建时间不一致时拒绝使用该计数，不能把权限失败或 PID 复用当作零。

具体窗口操作遵循当前用户约定；历史采样与当时约定见档案。


历史采样已[归档](../docs/archive/2026-11-15-workspace/candidate/frontend/NATIVE-PERFORMANCE.md)。
