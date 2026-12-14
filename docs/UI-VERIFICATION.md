# 桌面界面验证：项目回放优先

## 玩家交互

暂缓视觉精修不等于暂缓产品设计。涉及用户交互时，先从实际任务判断入口、操作顺序、信息层级、认知负担、布局和反馈，再沿现有设计语言组织界面；不把需求原文直接堆成提示和控件。用回放和相关状态截图检查流程与布局，有证据缺口再用隔离真窗验证；会点击、能通过测试不是体验验收。

## 默认入口

**当前 GPUI 启动器的前端验证，默认先用[开发专用 UI 回放](GPUI-UI-REPLAY.md)。** 行为、布局、画面、鼠标与键盘交互、动画都从这一入口选择合适的方式。操作临时夹具中的生产控件，不接管用户窗口、不触发系统弹窗或真实外部动作。

| 需要验证什么 | 首选方式 |
| --- | --- |
| 已有路径的行为回归 | 用 `--check`，无须取图时只检查状态和结果。 |
| 新页面或临时组合操作 | 用 `--live` 先观察控件，再选择窗口内输入、状态断言或取图。 |
| 静态画面、溢出、遮挡、配色 | 在相关状态取原尺寸整窗图，按需改变窗口尺寸；不必把整套流程录下来。 |
| 连续输入、中断恢复、动画细节 | 用 `timeline` 按真实节奏发输入，过程中不插截图；需要看的像素单独用 `sample_motion` 取帧。 |

同一条行为拿到足够证据就停止，不再用别的工具重复操作。局部动效优先挑关键交互片段（如筛选、打开详情、返回），统一测试数据、尺寸和操作顺序，分别核对触发前、过渡中、稳定后和返回。必要时补快速重复或中断；静态图不能当成动态品质或真实帧率的证据。

## 备用通路：只补尚缺的证据

**以下不是并列的常规验收步骤。** 仅在项目回放不适用或无法取得所需证据时，写清缺口并选最小的一条；已明确是系统级目标，不必先空跑一遍项目回放。

| 缺少的证据 | 备用方式 |
| --- | --- |
| 回放尚不能断言的组件状态、签名管理器回执、实际读写结果 | 用现有定向自动化、GPUI Kit 无头用例或直接读回事务结果。Windows 无头通过不能当成像素或宿主集成通过。 |
| 交给用户直接运行的构建或快捷方式 | 用交付的文件和参数在隔离资料下走一次正常入口，至少确认原生主窗实际出现。回放使用独立线程与测试启动路径，不能替代这项检查。 |
| 系统文件选择器、系统 IME、窗口焦点、跨程序拖放或原生辅助功能 | 在隔离真窗用能证明该系统行为的专用脚本或工具。没有同等专用方式才用 Computer Use，而且只操作缺失的片段。 |
| 只能在 Windows 窗口合成后看到的画面 | 用 [Windows Graphics Capture](https://learn.microsoft.com/windows/win32/api/windows.graphics.capture.interop/nf-windows-graphics-capture-interop-igraphicscaptureiteminterop-createforwindow) 按已知 PID/HWND 仅抓归属已核对的测试窗；不激活，不移动指针，不截用户桌面。无合格帧就记待验，保留系统捕获提示。 |
| 确实需要真实窗口的连续录像或原生手势 | 在支持的隔离环境中用 [Windows Sandbox + WinApp CLI](https://learn.microsoft.com/en-us/windows/apps/dev-tools/winapp-cli/sandbox-execution)。只投递测试构建和合成数据，操作和采集都明确指定 `--on sandbox`；沙盒录像不代表玩家主机的帧时间或手感。 |

WinApp CLI 使用前用 `winapp target snapshot sandbox --json` 核对已装工具和环境。来宾运行后原样使用返回的 `UiTargetArgs`，避免误指向宿主。沙盒缺失、依赖未获批准或采集不可用时，报告边界，不自动启用系统功能、重启或改用宿主输入。

## 启用备用真窗时

有游戏进程、用户正在游戏，或无法确认是否适合操作时，不激活宿主测试窗、不模拟全局键鼠、不截取前台或整个桌面。非游戏时可在本项目的隔离窗完成必要片段；不操作无关应用和资料，不读取无关窗口标题、内容或应用历史。

启动时记录测试窗口和进程归属；验收完成、换构建或异常中断后正常关窗，并复查本次的启动器及辅助进程退出。未响应时只终止重新核实过 PID 和隔离工件路径的专用进程。保留证据，不把测试进程留着当证据；仅在用户明确要求时保留窗口。

结果写清操作到哪一步、观察到了什么、还有什么未验。细微手感、观感和只有真人能察觉的微卡留给人工，不阻塞其他已能完成的验证。

### 应用资源使用

使用 `node scripts/gpui/resource-lifecycle-replay.mjs <exe> <新目录>` 检查三档切换、离页释放、内置图片恢复、模拟低内存时保留活动视图和均衡档的实际等待。详见[资源管理对照](research/STAGE3-RESOURCES.md)。

使用 `node scripts/gpui/download-idle-replay.mjs <exe> <新目录>` 检查回环慢下载的暂停、继续、查看已完成任务、展开下载源和取消。设置子进程变量 `YLMCL_VERIFY_IDLE_BROWSE=1` 运行目录滚动回放，额外停留 10.5 秒检查退场结束后仍可感知压力。计数只在开发回放提供。见[资源对照和采样边界](research/STAGE5D-2.md)。

### Windows 衣柜同设备路径

Windows 默认使用同设备 D3D11。显式设置 `YLMCL_WARDROBE_BACKEND=legacy` 可在独立测试进程使用 WGPU 对照。原生绘制失败只对当前衣柜会话回到原有路径。没有改变皮肤、设置或保存协议。

- 先用支持 `ui-replay` 的 Release 构建运行 `node scripts/gpui/wardrobe-surface-replay.mjs <exe> <新目录>`。在同一台机器与 DPI 下比较原样、原生和强制初始化失败的各张整窗图。失败注入仅编译进回放构建；不要拿冷打开的空白帧当最终图，也不要跨 DPI 对比。
- 用正常 Release 在用户确认可临时专注窗口时，分别运行 `scripts/gpui/measure-wardrobe-foreground.ps1` 的 `-Backend legacy` 与 `-Backend native`，各用新的 `-Output`。它只走正常启动入口和目标进程的 UI Automation，校验人物旋转后角度、关闭与回落，并记录私有提交、私有工作集和已加载模块。动作回执不等同于屏幕呈现时刻；两个运行的叠层、DPI 或物理尺寸不一致时不称为严格同条件。

### Windows 隔离窗口异常取证

确认测试窗的 PID、隔离 EXE 路径和测试资料归属后，可用微软签名的 [ProcDump](https://learn.microsoft.com/sysinternals/downloads/procdump) 只监视该进程的首个未处理异常：

```powershell
pwsh -File scripts/gpui/watch-test-window-crash.ps1 -ProcessId 12345 `
  -Exe 'A:\lab\fixture\ylmcl-gpui.exe' -ProcDump 'A:\tools\procdump64.exe' -Output 'A:\lab\capture-01'
```

等 ProcDump 确认已开始监视，再执行缩放等最短复现步骤。脚本不注册全局调试器，不改 WER 策略；中止时在该控制台按 Ctrl+C。保留原始 EXE、同构建的符号和 `target.json`。转储可能包含该进程的资料，只在本机保留，不加入仓库或对外发布。脚本检查小型转储的异常记录；已捕获异常但工具返回非零时，保留转储并单独报告退出码。失焦、正常退出和没有生成有效转储都不算复现。
