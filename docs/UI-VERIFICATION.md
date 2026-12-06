
# 桌面界面验证：不打断游戏

**普通应用在用时，可以正常切到隔离测试窗口操作。** 正在游戏或不能确认疑似沉浸场景时，不激活宿主测试窗口、不模拟全局键鼠、不截取用户当前窗口或整个宿主桌面。只需判断当前是否适合测试，不收集用户窗口标题、内容或应用历史。没有近期输入不代表游戏结束：游戏暂停、手柄或过场期间同样遵守。不能确认就走后台，不等待用户回复再继续其他工程。

| 需要验证什么 | 选择 | 证据边界 |
| --- | --- | --- |
| 菜单、控件、焦点、键鼠事件、窗口缩放后布局边界、页面状态与回调 | GPUI Kit 的 `TestAppContext` / `#[gpui_kit::test]`；通过测试窗口注入输入，不碰宿主全局键鼠 | Windows 上这条路线主要验证真实组件行为和布局约束；当前锁定的 GPUI 0.3.15 上游离屏像素后端覆盖 macOS/Linux，不能把 Windows 的无头交互断言写成真实截图。也不代替系统 IME、UIA、窗口管理器或显卡验证。[GPUI Kit 测试指南](https://gpui-kit.com/docs/test/) |
| 明显的漏绘、溢出、重叠、配色或绘制结果 | Windows Graphics Capture，通过本项目隔离测试进程已知的 PID/HWND 定位窗口，验明归属后只抓该窗口；不调用前台激活、不移动指针 | 使用 `IGraphicsCaptureItemInterop::CreateForWindow` 绑定窗体；取不到合格画面（例如窗口最小化、无帧或采集不可用）就记该项待验证，不转而截用户桌面或抢焦点救帧。仅在隔离窗内放公开/合成数据，保留系统现有捕获提示。[微软按 HWND 捕获接口](https://learn.microsoft.com/windows/win32/api/windows.graphics.capture.interop/nf-windows-graphics-capture-interop-igraphicscaptureiteminterop-createforwindow) |
| 重大改动涉及整窗、系统选择器、弹层、输入法、无障碍、安装或进程生命周期，前两条不足 | Windows Sandbox + WinApp CLI，使用来宾 PID 与显式的 `--on sandbox` 定位和操作 | 只投递测试构建与夹具。不映射真实启动器资料、世界或密钥；输入只发往来宾，截图写独立证据目录。沙盒不是宿主真实 GPU/驱动/显示器组合的替代。启动或恢复客户端有前台干扰、能力缺失或游戏性能压力时先不启动，别把命令改成在宿主运行。[微软 WinApp CLI 沙盒指南](https://learn.microsoft.com/en-us/windows/apps/dev-tools/winapp-cli/sandbox-execution) |

WinApp CLI 当前仍是预览工具。先用 `winapp target snapshot sandbox --json` 查看已装版本的能力与就绪状态；客体运行后的 `UiTargetArgs` 必须原样带上，漏写 `--on sandbox` 会指向宿主。沙盒缺失或命令不支持时报告边界，不自动启用系统功能或重启。Windows Graphics Capture 与已经存在、可能依赖前台焦点的脚本是不同验收路径；没有依赖批准或环境准备时，先做无头或其他不打扰的工作。

**细微体验仍由人验收。** 截图、测试和客观性能指标只回答它们能观察到的问题。对于只有使用者能察觉的微卡、手感和观感，必要时只问一个具体场景；无反馈标「待人工验收」，不阻塞其他工程。
