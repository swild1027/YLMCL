# GPUI 后台交互与整窗回放

这是当前 GPUI 启动器前端验证的默认入口。使用本页运行行为、整窗与动效验证；本工具拿不到所需证据时，再按[桌面验证指南](UI-VERIFICATION.md)选备用方式。

## 给 Agent 的通用会话

这是当前原生 GPUI 启动器的开发测试入口，不操作正在使用的启动器。它与固定场景共用真实窗口和独立夹具，但动作不再编译进 Rust：同一份开发构建可以反复换 JSON 用例，或者由 Agent 边看控件边发下一条指令。

先按下文构建带 `ui-replay` 特性的开发版，之后运行已有示例：

```powershell
$out = Join-Path ([IO.Path]::GetTempPath()) ("ylmcl-pointer-" + [guid]::NewGuid().ToString("N"))
node scripts/gpui/agent-client.mjs ./target/gpui-replay/debug/ylmcl-gpui.exe player $out scripts/gpui/pointer-sweep.json
```

也可以直接起 `ylmcl-gpui --ui-replay agent-player <新目录>` 或 `agent-operator`，走协议 1 的标准输入输出。进程先发 `{"event":"ready","protocol":1,"backend":"gpui",...}`；每次发送一行 `{"id":1,"action":{"op":"inspect"}}`，收到带相同 ID 的 `ok` 结果或错误，再根据结果继续。脚本助手也可作为 JS 模块引入 `startReplay`，在同一个窗口里按结果决策。

| 能力 | 指令和注意事项 |
| --- | --- |
| 发现当前控件 | `inspect` 列出实际可见、可观察控件的标签、角色、ID、路径、位置，以及已暴露的 disabled / checked / selected / expanded；它不是所有自绘节点的完整树。 |
| 稳定定位 | `target` 可以用 `{"by":"label","name":"游戏库","role":"Button"}`、`{"by":"id","id":"instance-library"}` 或 `{"by":"path","path":[...]}`。重名会报错并返回匹配路径，不会随便点第一个。未暴露语义的区域用 `{"by":"point","x":0.5,"y":0.8}`；这是当前窗口内的比例坐标，不是桌面坐标。 |
| 鼠标与键盘 | `move`、`sweep {to,ms,steps}`、`click`、`down`、`up`、`scroll {dx,dy}`、`press {key}`、`type {text}`。不按鼠标键的扫动不会触发点击；按住后可以用扫动构造应用内拖拽。输入事件送出不等于应用处理成功，应检查结果。 |
| 等待与证据 | `wait_for {target,timeout_ms,absent?}` 等控件出现或移除；`pause {ms}` 用于悬停计时；`screenshot` 返回原尺寸 PNG 路径；`resize {width,height}` 请求隐藏窗口的逻辑尺寸并读回实际结果。 |
| 可重复动效 | `sample_motion {trigger,reset,times_ms,reset_ms?}`。触发和复位动作支持 click、move、press；首帧前由调用方准备初始状态。每个检查点独立重放；返回目标时间、实际时间及 PNG，不冒充实时录像。不能安全复位的操作不适用。 |

开发接入自检：`node scripts/gpui/agent-smoke.mjs <开发版 exe> <新输出目录>`。它验证从真实窗口发现控件、输入过滤、目标缺失拒绝、按下与松开分离、同一标签在两个尺寸下导航，以及自行指定抽屉入场取样时间。纯悬停示例独立保存移入前、移入后、移开后的图片。

### 不提前写脚本，边看边做

开发构建完成后，打开一个持续的终端会话，使用全新的输出目录：

```powershell
node scripts/gpui/agent-client.mjs ./target/gpui-replay/debug/ylmcl-gpui.exe operator $out --live
```

等 `ready`，输入一行 JSON（不需要手写请求 ID）。先发 `{"op":"describe"}` 查看动作和限制，或发 `{"op":"inspect","query":"扩展","limit":5}` 只查需要的控件。按回复决定是用 ID、标签、完整路径还是比例坐标，再发下一条动作。目标不存在或条件没有满足时，会返回错误，通常可以重新观察，不用重跑已完成的操作。发送 `{"op":"close"}` 或关闭 stdin 结束。

终端日志如果换行或被截断，另开一条普通命令读原始 JSON。省略数字可读取最新一条非关闭响应：

```powershell
node scripts/gpui/agent-client.mjs --reply $out 4
```

`wait_for` 可显式选择 `visible`、`absent`、`disabled`、`checked`、`unchecked`、`selected`、`unselected`、`expanded` 或 `collapsed`。只有该语义状态真实可观察时才算满足；输入成功不代表状态达成。超时会同时报告目标是否可见和是否有可用的状态。原先的批处理 JSON、JS 客户端和固定回放并行保留。


用当前控件名或 ID 复用用例，改版后位置改变无需改脚本；如果控件语义变化、隐藏在未展开层级、或不再提供同一功能，请重新观察并调整选择器或步骤。视觉不变或截图文件存在都不能代替业务断言。

该入口只接受本地、受信任的测试指令，不监听网络，也不能附加到真实启动器。测试配置是一次性的，但它不是 OS 权限沙盒；不要向它输入账号、密钥，不操作真实外部下载、文件选择器或其他系统界面。关会话用 `close` 或关闭 stdin。闲置、命令数、图像数均有限制；`agent.ndjson` 保留结果，PNG 按需保存。系统焦点、原生拖出窗口、窗口外鼠标跟随、IME 和一次性掉帧不是此入口的验收范围。


### 真人节奏：一条连续时间线

在 Agent 会话发 `timeline`，就能让测试窗口按一只真实鼠标的顺序过事件，而不是先点、截图、再点。时间从本次动作序列开始算，单位毫秒：

```json
{"op":"timeline","lateness_ms":25,"events":[
  {"at_ms":0,"event":{"op":"move","target":{"by":"id","id":"suite-package"}}},
  {"at_ms":12,"event":{"op":"down"}},
  {"at_ms":32,"event":{"op":"up"}},
  {"at_ms":55,"event":{"op":"expect","target":{"by":"id","id":"activate-suite"},"state":"visible"}},
  {"at_ms":100,"event":{"op":"press","key":"escape"}},
  {"at_ms":133,"event":{"op":"expect","target":{"by":"id","id":"activate-suite"},"state":"absent"}}
]}
```

- **动作：**移动、按下、松开、滚轮和按键走真实 GPUI 事件入口。移动可以越过禁用控件；按下和松开要成对结束。按键目前是立即按下与松开的一次键击，不是物理键盘长按。
- **同一轮观察：**`expect` 检查当前控件状态；`paint` 看同一位置已有的背景绘制指令，适合对照悬停和浮层，不是读回截图。事件期间不写图；要看像素细节，用 `sample_motion` 另行重放。
- **判断是否成功：**命令返回表示时间线报告已生成，不等于测试通过。检查 `result.passed`，以及 `timing_ok`、`expectations_pass` 和每步 `target_ms / actual_ms / late_ms`。如果部分手势失败且仍按着鼠标，关闭本会话重试，不偷偷补一个可能提交操作的松手。
- **允许的物理差异：**在隐藏窗中维持约 60 Hz 的绘制机会，有延迟时先发到期的输入；这里的绘制次数不是 Windows 或显卡的实际呈现帧率。需要真实系统焦点、物理鼠标捕获或真实掉帧证据时，用隔离真窗另验。
- **验收：**`node scripts/gpui/agent-timeline-smoke.mjs <开发版 exe> <新目录>`。验收两段连续输入：不停顿扫过控件，提前离开不出提示，返回停够才出现，最后移开消失；动画入场中按 Esc，紧接着再打开然后关闭。没有在动作中截图。

把低层事件与等待分开的设计参考 [W3C WebDriver Actions](https://www.w3.org/TR/webdriver2/#actions) 和 [Playwright Mouse](https://playwright.dev/docs/api/class-mouse)，但此工具直接驱动 YLMCL 的 GPUI 窗口，不依赖浏览器。


### 下载中心连续分页回放

`node scripts/gpui/catalog-scroll-replay.mjs <开发版 exe> <新输出目录> [compact]` 使用回环项目目录与固定续页延迟，连续输入期间不截图。检查提前取页、未完成页尾、详情返回位置/焦点、Page Up/Down，最后保留画面和轨迹。脚本对子进程禁用真实 CurseForge 凭据。它验证玩家路径，不证明签名服主套件、公开源延迟或 Windows 呈现帧率。

## 首页和角色

运行 `node scripts/gpui/player-stage-replay.mjs <回放程序> <新目录>`。回放通过进程级 `YLMCL_REPLAY_LIBRARY` 选择空库、已安装和同名三组隔离资料。可选值 `empty`、`one`、`installed`、`twins` 只用于 agent-player。测试安装通过真实服务从回环源取得不含游戏类的内容，确认安装收据与下一步的 UI 后停止，不会启动这些样本。

`preview_inventory_motion {enabled:true}` 允许隐藏的玩家窗在窗口内接收模拟鼠标并应用原有物品栏摄像机。需要静态画面时设为 false。`inspect {query:"player-stage"}` 可检查当前选择、忙碌、效果偏好、实际绘制姿态与当前表面重画计数。系统或用户的减少动效仍然优先。它不会激活桌面、伪造系统前台或开启窗外指针采样。物理鼠标、桌面焦点和帧时间仍须独立验证。

## 整窗回放

整窗工具不是另一个前端。它和正常入口共用 `Workbench::open`，挂载真实 GPUI 工作区；只在 Windows 开发构建显式启用 `ui-replay` 时接收测试命令。它不替换旧 Tauri 的 Playwright 用例。

在仓库根目录的 PowerShell：

```powershell
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_PROFILE_DEV_INCREMENTAL = 'false'
cargo +1.100.0 build --locked --manifest-path desktop-gpui/Cargo.toml --target-dir target/gpui-replay --features ui-replay --bin ylmcl-gpui
$replay = './target/gpui-replay/debug/ylmcl-gpui.exe'
$player = Join-Path ([IO.Path]::GetTempPath()) ("ylmcl-player-" + [guid]::NewGuid().ToString("N"))
$operator = Join-Path ([IO.Path]::GetTempPath()) ("ylmcl-operator-" + [guid]::NewGuid().ToString("N"))
& $replay --ui-replay player $player
& $replay --ui-replay operator $operator
```

目录必须全新；打开里面的 `index.html` 可按步骤看原图。加 `--check` 则只运行交互断言，不取图，仍保留 `trace.json` 和报告。以后改完代码要重建；重复检查同一构建则直接重跑对应命令。

| 场景 | 当前覆盖 |
| --- | --- |
| `player` | 首页、实例库、下载目录、下载任务、失败详情及返回、Java 环境、运行诊断、设置、回首页 |
| `operator` | 未载入签名套件的服主工作区、扩展抽屉滑入和展开、Esc 关闭、切回玩家端 |

- **隔离：**测试入口不接收产品资料目录。每次新建临时资料，使用回环版本数据，通过真实应用服务建立两份样本实例和一个故意失败的整合包任务。预先消费自动扫描标记；不触发全盘扫描、联网安装、登录或 JVM。测试结束退出并回收资料，只保留证据。
- **可重复：**复用真实控件 ID，通过 GPUI Kit 注入窗口内事件，等待实际页面和任务详情就绪，而不是直接改路由冒充用户操作。取图前和操作前后核对隐藏/非前台状态。有些页面仅验到达；通过不等于验证了所有业务状态。
- **视觉：**保留原分辨率的 GPUI 绘制结果。玩家首页取图另外等待默认横幅在实际像素中绘制，不能把图片未解码时的占位当作完成。抽屉用独立重放分别采过渡中和展开后，不能当作连续录像或真机帧时间。服主套件内部、系统文件选择器、IME 和旧壳不在这次整窗回放的覆盖内。
- **实测：**本机记录到 10 张玩家图、5 张服主图，尺寸 2858×1526；抽屉过渡图约在触发后 56 ms。全图模式把交互、读回和写图分开计时。该次玩家运行 2.15 秒、写图 2.00 秒；服主运行 1.47 秒、写图 0.97 秒；玩家不取图约 0.94 秒。均不含编译，另有约 50 ms 的测试资料准备时间。
- **配置边界：**其他 GPUI 项目能借用后台帧读回和证据组织方式，但本工具不会连接或接管任意 GPUI 应用。入口、数据和用例目前都由 YLMCL 持有。新增用例优先复用现有场景和测试控件，不另写一份页面。隔离方式参考 [Playwright 的测试上下文](https://playwright.dev/docs/browser-contexts)；语义操作与像素分别验证，沿用 [GPUI Kit 测试指南](https://gpui-kit.com/docs/test/)。

## 整窗动效精查

```powershell
$motion = Join-Path ([IO.Path]::GetTempPath()) ("ylmcl-motion-" + [guid]::NewGuid().ToString("N"))
& $replay --ui-replay operator-motion $motion
```

用的是与普通回放相同的构建。这是单独的深度场景，不增加 `player`、`operator` 或 `--check` 的常规开销。报告支持前后切帧、拖动、慢放入场、放大抽屉和打开整窗原图。

- **输入基准：**时间从窗口内释放鼠标键起算，不把前置移动和按下的耗时混入入场时间。报告分别显示目标取样时间和实际绘制时间。
- **两种证据：**独立重放 12 次，每次只读回目标画面，避免同步像素读取拖迟后续输入。另做一次连续打开，只记录按钮左边缘的物理像素位置，不在动作期间读回图像。曲线、圆点和当前播放位置用实际时间对齐。
- **中断：**采集动作前、入场途中按 Esc 后、以及不隔着取图立刻重新打开的画面。比较中断后的背景采样值与动作前基线，同时检查抽屉控制是否仍存在。
- **适用边界：**它能检查可复现动画的位移、遮挡、背景明暗变化、取消和重开。它不是高帧率连续录屏；不能保证捕获偶发的一帧，也不是 GPU 呈现帧时间。报告的“背景变暗”是固定区域的 RGB 加权值变化，不是测光结果。真实掉帧和手感仍用独立 Windows 会话验收。


## 单控件动效取帧试验

在仓库根目录的 PowerShell 执行。先构建一次，之后直接复用同一可执行文件：

```powershell
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_PROFILE_DEV_INCREMENTAL = 'false'
cargo +1.100.0 build --locked --manifest-path desktop-gpui/Cargo.toml --target-dir target/gpui-replay --features headless-ui --example ui-replay

$out = Join-Path ([IO.Path]::GetTempPath()) ("ylmcl-picker-" + [guid]::NewGuid().ToString("N"))
& ./target/gpui-replay/debug/examples/ui-replay.exe $out 1
```

末尾的数字是同一进程内重跑次数（1–20）。每轮检查业务回执、键盘焦点和关键像素；保留最后一轮的七张 PNG，或第一轮像素检查失败的 PNG（非零退出）。`replay.json` 分开记录窗口初始化、预热、各轮取证、PNG 写入，以及每帧读回耗时。采样时间相对于该次打开或对应动作，不是一条连续视频的时间轴。

## 证据与取舍

- 独立开发示例挂载生产版本选择器，只给它合成版本数据；不启动玩家工作区，不连接真实账户或世界。输入走 GPUI Kit 的窗口内事件。每次输入和取帧前后检查测试窗是否隐藏、是否抢到系统前台。
- Windows 的 GPUI 无头交互后端不提供像素。本试验使用隐藏的 Windows 原生窗，调用 DirectX 渲染器的 `Window::render_to_image()`。窗口像素以控件附近的原生分辨率裁切，不截图桌面、不回退到系统全局键鼠。
- 同一次动画连续读回会拖慢后续输入。初次观察单帧同步读回约 120 ms，拖过了 150 ms 的打开动画。改用相同初始条件独立重放，分别取 20/50/80 ms 附近的样本；测试中断和立即重打开的回合，在动作之前不读回。
- 2026-12-07 的本机实测：单次进程端到端 **2.26–2.28 秒**（三次；不含编译）；同进程六次，单轮 **1.30–1.34 秒**（不含启动、预热和写图），均通过检查。增加取景一致性检查后重建复测三次，单轮 1.40–1.44 秒，也均通过。复用主要省掉一次性启动与预热，以及不需要的写盘；不是采集能力的来源，不推荐为此先做跨命令常驻服务。
- 这是有重复条件的视觉采样。不能检出一切只发生一次的闪动，也不是 Windows 合成器、物理输入、IME 或玩家设备帧率的证据。以 [Playwright Trace Viewer](https://playwright.dev/docs/trace-viewer) 的时间与动作对齐为参考；不把这组样本冒充连续录像。
- [WinApp CLI v0.8.0](https://github.com/microsoft/winappCli/releases/tag/v0.8.0) 在本机便携执行通过，官方沙盒预检失败。该机器为 Windows 11 家庭中文版，[Windows Sandbox 不支持 Home](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/)。没有启用功能、启动来宾或在宿主注入全局输入。需要真实系统手势或连续录屏时，在受支持的隔离 Windows 环境验证。

### 第六阶段用户路径

- [游戏详情](../scripts/gpui/game-details-replay.mjs)覆盖筛选、密度、情境帮助、同名世界、取消复制、精细导出预览及返回。
- [仅创建与继续安装](../scripts/gpui/created-game-replay.mjs)在 900 × 620 的六个独立空库里记录创建时 ID，对照同表单、首页、返回后继续、改名、另建、改版本。任务返回后还须打开原任务。只点标有「安装游戏」的首页按钮，绝不启动回环游戏文件。
- [资源页与同名目标](../scripts/gpui/resource-routes-replay.mjs)使用带 `ui-replay` 的本地调试构建。传入可执行文件和一个新目录。三个独立进程分别覆盖没有合适加载器时准备游戏、未连接来源时访问设置、同名游戏安装真实回环 ZIP。断言返回前后的来源、结果、位置、游戏选择和最终文件归属，关闭后清除临时游戏目录。回放不需要真实凭据。
- [获取游戏](../scripts/gpui/acquisition-replay.mjs)覆盖空库创建、可选加载器不可用、安装收据、取消移除和不可安装的资源。普通文件与整合包另用[连续下载](../scripts/gpui/download-completion-replay.mjs)。
- [设置与位置](../scripts/gpui/settings-experience-replay.mjs)用 `YLMCL_REPLAY_LIBRARY=storage` 新建隔离资料及临时自选根，分别模拟已移走、同名替换。实际清理仅针对这次回环下载产生的缓存。在测试目录以外不要随意替换脚本的目标。均以 `node <脚本> <回放程序> <新目录>` 运行。

### 拖入本机文件

[拖放回放](../scripts/gpui/drop-intake-replay.mjs)使用 `--features ui-replay` 开发构建和新目录，安装用例需要允许回环夹具的 Debug 配置。每种模式使用不同输出目录。

```powershell
node scripts/gpui/drop-intake-replay.mjs <exe> <新目录> player
node scripts/gpui/drop-intake-replay.mjs <exe> <新目录> write
node scripts/gpui/drop-intake-replay.mjs <exe> <新目录> operator <本机测试签名套件.zip>
node scripts/gpui/drop-intake-replay.mjs <exe> <新目录> extra <本机测试签名套件.zip>
node scripts/gpui/resource-drop-replay.mjs <exe> <新目录> compact
node scripts/gpui/resource-drop-replay.mjs <exe> <新目录> light
node scripts/gpui/delete-instance-replay.mjs <exe> <新目录> light 6300
node scripts/gpui/mod-desk-replay.mjs <exe> <新目录> compact
node scripts/gpui/task-history-replay.mjs <exe> <新目录> light
```

资源回放核对候选排序、加载器要求、原件变化、覆盖保护、存档选择及同一批中部分成功。删除回放在清理期间打开另一份游戏，再检查所处页面和相邻游戏文件。界面恢复与磁盘结束分别计时，脚本时间含等待、轮询和截图开销。模组回放检查依赖提醒和撤销，任务回放检查历史翻页、游戏名筛选和从详情返回。

`file_drop` 的 `action` 可为 `enter`、`submit`、`cancel` 或 `shell`。只接收该回放目录下带测试标记的 `drop-samples` 内的文件名。前三者使用 GPUI 窗内事件，可以观察拖入而不松手、取消和批量选择。最后一种由 Windows Shell 创建单项文件数据对象，在同一 GUI 线程上调用本窗口注册的 OLE 接收器。回放不触碰系统剪贴板，不移动系统鼠标。它未验证资源管理器到启动器的物理手势、跨进程权限差异和窗口管理器行为。

`player` 核对格式、去向与取消，`write` 在隔离资料中验证实际写入。服主验收要求构建时嵌入对应测试公钥。套件会在本次资料内启用和停用，服务器只使用新建的测试目录。禁止把真实服务器或玩家资料放进该目录。测试结束后回收输入，保留截图与回执。

[权限查询插件回放](../scripts/gpui/permission-bridge-replay.mjs)使用与服主工作台相同的三个测试环境变量。只在新的临时目录建无字节码的 JAR，分别验证 Paper 声明版本过低、未知核心、预览后改变依赖导致旧确认失效、重新核对后仅进入签名草稿。不安装插件，也不把目录证据当作运行时权限。

[存储接线回放](../scripts/gpui/storage-paths-replay.mjs)以本机 NTFS 为测试前提，传入 Windows 调试版可执行文件及一个新输出目录。从两次 Shell 投递开始，核对写盘前后的文件身份和链接数、同名游戏、同长度变更失效、全局停止确认取消和单侧退出。生成的可写资料由测试单独清理。

[衣柜](../scripts/gpui/skin-collection-replay.mjs)与[单份游戏的身份和文件补全](../scripts/gpui/identity-files-replay.mjs)同样传入调试版程序和新输出目录。前者只向全新回放配置放入合成账号索引，网页路线不点击外部跳转。两者都在正常与异常出口清理游戏资料。

### 备份找回和 Forge 预取

- `node scripts/gpui/world-backup-replay.mjs <回放程序> <新目录> dark`。可将末尾换成 `light`。生成八份独立存档，其中两份同名。通过真实控件打开、备份、关闭、再次解锁、回到旧进度，并核对存档和额外资料。仅使用回放生成的测试口令，不提供玩家路径。系统路径选择在 GPUI 无窗口测试中通过模拟的路径回复覆盖。
- `node scripts/gpui/installer-flow-replay.mjs <回放程序> <新目录> check`。需要 `YLMCL_COMPAT_JDK` 指向隔离测试所用的 JDK 17。仅该开发场景会用它编译仓库中固定的 Java 样本。运行 6 个本地处理步骤，HTTP 服务只监听环回并返回自己生成的内容。不会运行 Minecraft 或外部整合包的代码。每个模式都使用新目录。
- 安装回放的 `pause` 和 `cancel` 分别检查准备文件时暂停再继续、暂停后取消及清理。用 `timing` 在不做中途截图时采集阶段用时。`baseline` 用于载入相同测试夹具的旧引擎对照，只收集旧版已有的事实。产物 `measurements.json` 不含任务路径或凭据。
