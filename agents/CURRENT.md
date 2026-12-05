# 当前交接

## 主仓

主仓 `dev/main` / `main`，独立原生壳第一步 `cfb49f6`；人物/衣柜和窗口策略 `69bf700`，窗外跟随、披露箭头和焦点修复 `86b4720fb7df13f4dfdb47f6ad0ecd5917f694f8`。旧 Tauri 仍是默认入口，未切换、推送或发行。**双端样板已能跑真实业务，但整体视觉和交互尚未验收，完整迁移继续。** 路线和门槛见[迁移与验收表](../docs/GPUI-MIGRATION.md)。

**现场。** 继续用主仓，未新建关联树。原有 33 个已跟踪修改、两个未跟踪 VersionArtwork 文件未混入提交，根/Tauri 锁及新增的 GPUI 工作区锁各留原工作区的 `ylmcl-app → rayon` 差异。已有下载候选、验证树和证据见 `git show 9233169:agents/CURRENT.md`。原生锁在不含未提交代码的源码归档上独立验证。

**制品。** 本机 `lab/diagnostics/runs/gpui-native-pilot/avatar/原生双端体验版 · 86b4720/启动 YLMCL · 隔离资料.lnk` 载入专用三实例资料和 QA 签名套件。EXE 从 `git archive 86b4720` 锁定 release 构建，SHA-256 `DBF34A989F054A347C6431CB2A4E77B83A977C44E13F33F0C0AA33694AF72B65`。这是测试公钥制品，不是生产发行包。旧样板和所有对照保留。

**已验。** 首阶段隔离 Fabric 1.20.1 进世界、保存退出。本阶段三次真实 Minecraft 窗口分别验证保持、最小化、销毁重建；启动实例按已显示的账号传递。服主签名套件/Vanilla 26.3 在干净制品上重验开服至 Done、切页、日志、停服/保存。两次本机回归含十格式有/无封面共 20 次测试 JVM；旧壳 release 14 通过、1 忽略。原生 7 项通过；真窗验证真实 PNG、无效图片不覆盖、仅预览不改实际皮肤、重开/复位、键盘、拖拽和 Esc 焦点恢复。干净制品另跑 `scripts/gpui/verify-wardrobe.ps1`；其文件选择器验证只向测试进程的原生对话框写入路径。在线真实账号未实测。

**视觉与性能。** 三组同身份、同鼠标位置，旧/新真窗人物剪影 IoU 0.9948–0.9982；减少动态时人物区域不同像素为 0。920×640 的前台窗口左右外侧实际移动验证过跟随，详见 F124、F125。带人物后采用小显存块配置与按需 GPU 出图，不沿用早期不含人物的约 100 MiB 结论。干净 GPUI / 当前工作树旧版：各五次交错运行、各 19 条实例记录，启动按钮可用中位数 437 / 899 ms，实际人物像素可见 729 / 928 ms，宿主进程树工作集 189.0 / 441.2 MiB（未清页缓存，非同功能全盘验收）。证据均在 `lab/diagnostics/runs/gpui-native-pilot/avatar/`：`pose-comparison.json`、`reduce-motion.json`、`gestures.json`、`policies.json`、`clean-ab.json`、`clean-smoke-rerun.log`、`clean-wardrobe.png`、`clean-server-live.png`。

**接下来。** 优先把服主页从功能样板变为与旧版同层级的工作区（侧栏选服、运行概况/终端、状态和回执）；原生就地选择器应同批在玩家长版本和服主来源验证。再补首页各实际入口、旧 WebView 偏好的一次性导入、备选显卡/主题、大列表和交互帧时间。GPUI 当前可写独立偏好，无权据此假设旧用户偏好已迁移。没有待用户决定事项。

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
