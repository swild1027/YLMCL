
# 桌面界面验证：不打断游戏

**普通应用在用时，可以正常切到隔离测试窗口操作。** 正在游戏或不能确认疑似沉浸场景时，不激活宿主测试窗口、不模拟全局键鼠、不截取用户当前窗口或整个宿主桌面。只需判断当前是否适合测试，不收集用户窗口标题、内容或应用历史。没有近期输入不代表游戏结束：游戏暂停、手柄或过场期间同样遵守。不能确认就走后台，不等待用户回复再继续其他工程。

| 需要验证什么 | 选择 | 证据边界 |
| --- | --- | --- |
| 菜单、控件、焦点、键鼠事件、窗口缩放后布局边界、页面状态与回调 | GPUI Kit 的 `TestAppContext` / `#[gpui_kit::test]`；通过测试窗口注入输入，不碰宿主全局键鼠 | Windows 上这条路线主要验证真实组件行为和布局约束；当前锁定的 GPUI 0.3.15 上游离屏像素后端覆盖 macOS/Linux，不能把 Windows 的无头交互断言写成真实截图。也不代替系统 IME、UIA、窗口管理器或显卡验证。[GPUI Kit 测试指南](https://gpui-kit.com/docs/test/) |
| 明显的漏绘、溢出、重叠、配色或绘制结果 | Windows Graphics Capture，通过本项目隔离测试进程已知的 PID/HWND 定位窗口，验明归属后只抓该窗口；不调用前台激活、不移动指针 | 使用 `IGraphicsCaptureItemInterop::CreateForWindow` 绑定窗体；取不到合格画面（例如窗口最小化、无帧或采集不可用）就记该项待验证，不转而截用户桌面或抢焦点救帧。仅在隔离窗内放公开/合成数据，保留系统现有捕获提示。[微软按 HWND 捕获接口](https://learn.microsoft.com/windows/win32/api/windows.graphics.capture.interop/nf-windows-graphics-capture-interop-igraphicscaptureiteminterop-createforwindow) |
| **重大 UI 改动的高级视觉验证**：动画和转场、弹层进入与返回、拖动和缩放、连续操作及中断恢复、动态中的视觉层次与节奏 | Windows Sandbox + WinApp CLI，在来宾实际操作并录制关键片段，必要时配合逐帧截图；有针对性地对照新旧版本、尺寸和主题 | 只投递测试构建与夹具，不映射真实资料、世界或密钥。操作和捕获明确指定 `--on sandbox`，输出放独立证据目录。这条路线主要审动态与整体观感，不是常规全量功能跑测；也不把沙盒的 GPU、驱动或帧时间当成玩家主机或人的手感。启动会打扰游戏时暂缓，不换成宿主输入。[微软 WinApp CLI 沙盒指南](https://learn.microsoft.com/en-us/windows/apps/dev-tools/winapp-cli/sandbox-execution) |

WinApp CLI 当前仍是预览工具。先用 `winapp target snapshot sandbox --json` 查看已装版本的能力与就绪状态；客体运行后的 `UiTargetArgs` 必须原样带上，漏写 `--on sandbox` 会指向宿主。沙盒缺失或命令不支持时报告边界，不自动启用系统功能或重启。Windows Graphics Capture 与已经存在、可能依赖前台焦点的脚本是不同验收路径；没有依赖批准或环境准备时，先做无头或其他不打扰的工作。

**动态审查按交互片段做，不按页面凑截图。** 从改动影响最大的路径挑片段，尽量让新旧版本使用相同数据、窗体尺寸和操作顺序，录下触发前、过渡中、稳定后和返回；适用时再看快速重复或中途打断。比如审下载中心，不只看详情页的静态排版，还要看筛选后打开详情、再返回列表时，滚动位置、视觉重心和焦点是否自然衔接。审查记录写清楚具体场景、已观察到的问题和未验部分，不用一组静态截图代表动态品质。

无头示例：在 Windows MSVC 开发环境运行 `cargo +1.100.0 test --locked --manifest-path desktop-gpui/Cargo.toml --features headless-ui panel_grants_are_independent`。它点击生产接入表单的权限控件，验证默认不授权、两项权限独立，以及控件没有相互遮挡，不创建真实前台窗口。

**细微体验仍由人验收。** 截图、测试和客观性能指标只回答它们能观察到的问题。对于只有使用者能察觉的微卡、手感和观感，必要时只问一个具体场景；无反馈标「待人工验收」，不阻塞其他工程。
