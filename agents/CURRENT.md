# 当前交接

## 主仓

`dev/main` / `main`。此前业务样板 `cfb49f6`、人物衣柜 `69bf700`、焦点/窗外跟随 `86b4720`、验收 `2085fc0`。本地新提交 `026b8112a97abbf1a0f01283c302e2be9d9bdcde` 修复关闭的 stderr 将诊断变成下载 panic；`1cf36f0c1ede704583ff0c29d9087e3a5d377df1` 接通服主运行/启动/交班工作区、双方就地选择器、真实安装与持久任务记录。未推送、发行或切换默认壳。

**用户最新验收纠正。** 交到手的构建仍是工程样板。截图/剪影相近、业务能跑、内存低，均不能证明连续动作顺滑或审美与层次等价。用户在左下人物移动途中感觉微顿，并指出原版许多结构性设计和小交互未迁入。优先修复连续跟手节奏，再从整张玩家首页和它的真实操作、返回链路验收，不能先横向铺满半成品菜单；双端整体品质仍未过关。

**现场。** 主仓原有 33 处已跟踪和两份未跟踪 VersionArtwork 仍留工作区；三份 Cargo 锁在混合树各保留原有 `ylmcl-app → rayon` 差异。下载管理器仅暂存本次诊断替换，保留并行工作的其他差异。旧 Tauri 仍可运行；旧签名管理器仍独立持有服务端 JVM。没有候选关联树。上一份用户可体验的干净制品：`lab/diagnostics/runs/gpui-native-pilot/avatar/原生双端体验版 · 86b4720/启动 YLMCL · 隔离资料.lnk`；此前证据和 SHA-256 见 `git show 2085fc0:agents/CURRENT.md`。

**双端证据。** `lab/diagnostics/runs/gpui-native-pilot/operator/`：两个同名测试服以父目录区分并按 ID 操作，甲真开服至 Done、乙无可用终端指令且没有生成世界、切回甲发 list 有真实回执、保存并停服；工作台配置、带修订号交班和选择重开实测。Shared picker 精确回车、Esc 撤销、焦点返回；真实原版 1.21.1 安装提交（3,947 个文件）并到达游戏加载画面。另一份空目录 Fabric 1.21.1 在来源冷却后未提交；原任务第 2 次尝试因控制台断管道失败（F126），修复后第 3 次用同一任务/主动断开 stderr 完成提交，未放宽校验。根 nextest 963 通过、15 跳过；共享下载 42 项、20 次测试 JVM、旧壳 14 通过/1 忽略、GPUI 13 项及定向 Clippy。旧/新停服概况冷暖交错的测量在 `server-ab-rc.json`（含已签名管理器并去重）。这些不是整套产品或同画质性能的验收结论。

**在做。** 新旧实际合成画面的输入轨迹测量位于 `lab/diagnostics/runs/gpui-native-pilot/motion/`，脚本在 `scripts/gpui/`。测量必须分清消息重放、真实鼠标、窗内/窗外、画面间隔与真实输入延迟；用户接管输入就停止，不把一次未能复现说成没有问题。下一步是人物动态、完整首页（实例信息和操作层、游戏架和资源入口、身份区）以及同任务对照。资源下载的双端来源切换、旧 WebView 偏好无损移交、远程面板/全量管理、大列表和其他平台仍待迁验。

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
