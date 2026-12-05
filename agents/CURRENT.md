# 当前交接

## 主仓

`dev/main` / `main`。产品提交 `aca82cf20be76a69a2e23590e1ebc01b6024479d`（共享选择器的鼠标提交），前置 `671d51320f3e4886dfc12ad79bce8372051d30fb`（玩家业务/基准清点）和 `3b42644d4f57aca9f4f23f2243664b3bbe23ea61`（侧栏人物合成帧与测量）。旧壳仍默认、可回退。无推送或发行，无关联候选树。三份 Cargo 锁的既有 rayon 差异、原有未提交源码和 VersionArtwork 未纳入。较早真实开服、Fabric 菜单/世界/保存退出、安装任务断管道修复见 `46af6f0:agents/CURRENT.md`。

**最新验收范围是整个启动器的每一个前端、每一个可交互控件**，不是只做首页。旧窗口实际操作、原后端、设计意图三者对照后，在新窗口重走并读回状态。截图不能替代按下/抬起、取消、还焦、动效或层次；更换设计须说明并证实改善。详见[全量范围和签字方式](../docs/GPUI-PARITY.md)。这是工程候选，双端整体仍未验收。

**实际对照现场：** `lab/diagnostics/runs/gpui-native-pilot/home-824c68ba/`。旧玩家 `player-control-record/observations.json` 收录 37 个界面状态，33 组导航/操作走通；旧签名服主 `operator-traced/observations.json` 收录 21 个状态、25 组导航/操作走通。两者区分观察到的控件、受信任输入、成功步骤与失败；这些不是 58 个页面通过，更不是逐控件覆盖率。包括玩家六页、详情四标签、社区分类及任务/返回、设置分组与浮层；服主多个区域及子页、两种备份、建服、远程入口。远程表单没有绑定真实面板。

**本轮原生变化与实操：** 图景/实色题签/管理条分层，三行架保留当前项，标题搜索、独立行管理、真实实例库基本路由、便签乐观保存、本地 Mod 开关；本地包估算/保存修复材料/任务、三个社区入口、来源及文件/目标选择、任务返回浏览。原生 Windows 实操抓到弹层闭合却未提交来源（F127）。`clean-player-dialog.log` 和 `player-flow-a5621c534d26419fb50141315e843cfc/`：13 组，四个隔离实例；不误选、便签真正清空、Mod 文件后缀往返、坏包失败任务、搜索返回与重开。UIA 直接设空字符串曾未写入；此轮是键盘 Ctrl+A/退格 + 读回持久化，不替所有辅助技术签字。`clean-catalog-strict.log` 验精确版本/加载器和 Esc（此次不安装）；`clean-operator-strict.log` 和 `operator-1838eeda547448239b503ec87268a92f/` 验双同名服开停、指令、交班和重开，完整 stderr 与退出码正常。此前工作树有一次关闭阶段 UIA panic，记录 F128，保留为切换阻断项，非已修复。

**制品与画质：** 干净 git archive 编译的 `YLMCL-GPUI-aca82cf.exe`，SHA-256 `AAFD6452BBEBDC5FEF64ED34FBE72E2F0EB395F7EC303E079772121D911C6877`；须显式指定隔离数据，未替换上一份用户启动入口。独立原生测试 15 通过、1 硬件项单独实跑通过。硬件参照对比覆盖经典/纤细、半透明外层、两种尺寸、四种姿态，不是对手感的评价。宽窄真窗按同一封面查看并修正窄窗图景溢出、GIF 封面。人物物理轨迹原始记录在相邻 `motion/`，仅在空闲前台运行，区分窗内外；干净构建的 `physical-reference.json` 为 160 Hz 同机真实鼠标采样：窗外匀速段画面更新间隔 P95 新 7.24 ms、之前交付的 GPUI 样板 36.99 ms、旧 WebView 7.14 ms。一次轨迹说明该条件下的微顿改善，不代表窗内所有姿态、其他负载或全部动效合格。

**继续：** 原生仍缺完整工作区/标题栏、账号与原有偏好、全量库/编辑/资源目标与命名、Java、诊断、服主玩家权限、创建维护、世界回退点/整服恢复、远程两种面板及若干条件窗口。按范围索引扩大逐控件旧/新实操；分支无夹具、仅探索到入口或只测单端都不能勾选成对通过。下一阶段修复无障碍关闭与读回时序、核对连续跟手，在这些基线上再分整条真实业务链迁移。

## 上一份桌面体验制品

主仓 `dev/main`、分支 `main`。产品 Java 选源 `b4afb3e74cdeaec3bd5d7daa8dc4688319d1e381`，干净构建所需的深扫代码位置修复 `fd767ce1d35b4a466cbe66d3c6b6e70f91bbf4d8`。Windows x64：Temurin 在 GitHub、清华、中科大和南阳理工之间按 ZIP 短样本排序，自动补装另以 Azul Zulu 同大版本正式版参与；手动选定发行版不换厂商。共享下载/续传与校验，原有兼容本机 Java 优先。服主建服准备 Java、玩家和加载器安装共用自动入口；未跑真实完整建服或进入 Minecraft 世界。详细边界见 [F120](FAILURES.md#f120--java-的单源慢路与厂商-api-的近似大小)。

**验收。** 独立树 `../trees/java-source-verification`，分支 `codex/java-source-verification`，HEAD `83a04a32dc236170f735b7f1de64503e71dffc78`，与产品 `fd767ce` 文件内容相同，干净。32 项 Java 回归、17 项扫描回归、启动规划和 20 次真实测试 JVM、版本库 Edge 回归、公网 Java 8 自动选源至安装约 12 秒并执行 `java -version`、独立执行经官方 SHA-256 校验的 Zulu Java 8。3 个国内镜像完整 ZIP 均符合 Temurin 官方 SHA-256。证据统一在 `lab/diagnostics/runs/20261204-java-sources/`。

**交付。** 优化桌面制品在 `lab/history/java-source-20261204/Java 智能选源版/`，独立资料快捷方式不写用户现有资料。旧 Java 任务和存档未改；其他未提交文件、现有候选及未提交并行候选说明都保留。未推送或发行。深扫及统一诊断的前一轮证据和制品仍见 `git show ababba1:agents/CURRENT.md`。

## 本机验收与历史

- 本机开发总目录为 `<workspace>`，当前主仓是 `dev\main`。日常只使用这一棵工作树。有并行任务才在主仓之外新建关联树，结束后留 Git 引用、独有成果和必要证据。
- 当前体验在总目录的 `lab\experiences`；朋友提供的私有配置只作回归输入，独立于可重建的源码。服务端样本、存档和签名材料均不进 Git。开发者无需持有这些私有材料也能执行常规检查。
- 上一份完整状态和各候选 SHA：`git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:agents/CURRENT.md`。旧报告的本机路径保留当时含义，迁移映射由本机总目录的索引说明。
- 当前产品的边界仍见[路线](../docs/ROADMAP.md)、[世界回退点](../docs/WORLD-POINTS.md)与[失败案例](FAILURES.md)。历史材料只存 Git，不复制到当前主工作树，见[历史索引](../docs/archive/README.md)。

整理验收：从工程整理提交 2ed70b1 的独立浅克隆执行仓库检查、锁定依赖安装、工作区 Rust 检查、原生前端与 Windows 桌面壳构建、前端单测及浏览器回归。历史归档可选校验覆盖 90 项来源、87 份去重原件；常规构建不读取历史提交。服主配置样本、两份回退点记录及玩家体验窗口在新路径另验。

## 工具链

- 主仓 `dev/main` / `main`，迁移对照基线 `7e7670c` 加原有未提交代码；未建候选树，未提交的产品改动及两份锁文件原样保留。CI 固定 nextest `0.9.152`，适用于根 Rust 与独立 Tauri，4 路、零重试、分工作区 JUnit；另跑 doctest，不改真 JVM、故障注入和前端入口。`jq 1.8.2` 仍是可选工具。
- 同机隔离构建验证：根 Rust 944 通过、13 忽略，独立 Tauri 18 通过、1 忽略；与旧 `cargo test` 逐用例名和忽略状态一致。根串行测试程序报告耗时合计 141.25 秒，nextest 执行阶段 44.14 秒，均不含编译；两边 doctest 通过，native 前端构建、单包正式入口和仓库检查通过。全量 fmt 在原有 Rust 源码上失败，未为通过检查改动产品；GitHub Actions、原生真窗和真实游戏未执行。共享旧目标目录曾错误引用源码中已不存在的枚举成员，隔离目标目录后未复现。
- `cargo-deny 0.22.3` 独立审计根与 Tauri 的 Windows x64 依赖图。两边来源和禁用策略通过；拒绝 crates.io 的本机反例返回来源检查失败。直接拉公告库超时，使用官方 RustSec 提交 `7720381ba9643c278c87f0a39c94c5e129d1522d` 的归档离线扫描，根发现 `libsqlite3-sys` / `url` 安全公告，Tauri 另有 `cookie`；CI 只报告公告，未添加忽略或调整依赖。两边许可证清单已输出，未设分发许可证门禁。日志和报告在 `lab/diagnostics/runs/20261205-122352-rust-quality/`。

### GPUI 本机开发

- 主仓 `dev/main` / `main` 的产品、依赖和锁文件未改，未建立候选树。独立开发实验目录 `lab/tooling/gpui-kit-0.12.0/` 固定 GPUI Kit `0.12.0`、GPUI `0.3.15` 与 Rust `1.100.0`（含 Rust Analyzer、rustfmt、Clippy 和 rust-src）。入口 `gpui-kit-smoke/dev.ps1` 按需初始化 x64 MSVC / Windows SDK 和 VS 自带 CMake；主仓默认 Rust `1.99.1` 和全局 PATH 未替换。1.99 的 GPUI 宏构建失败与新工具链的成功证据分别留在上述实验目录。
- 已安装 Longbridge 同一发布提交 `7fa360ad951364126c9d76b4842e2765b054c19f` 的 `gpui-kit` 和 `gpui-kit-design-guides` 用户级 skill。安装前静态审查与安装后逐文件校验覆盖 29 个 Markdown 文件；不包含可执行辅助脚本。Windows 锁定构建、依赖来源检查和示例格式检查通过；真窗口记录按钮从 1 到 16 的事件，关闭后正常退出。详见实验目录 `README.md`、`verification.txt`、`native-run.log`。这是 GPUI 验证样例，不是 YLMCL 玩家端或服主端迁移，也未测试其他平台。
