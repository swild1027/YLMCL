# YLMCL 开发与工程入口

面向 GitHub 的公开介绍见根 [README](../README.md)。本文件是开发、构建与维护入口，保留工程边界、验证命令和当前限制。

Minecraft 启动器：Rust 内核与应用服务、CLI、Tauri 桌面壳和 React 前端。必要功能保持内建，工程内部保持低耦合、高内聚；服务端管理是后续按需分发的独立套件。

已接通真实实例、离线身份、安装任务、手选 Java、启动和运行会话；M2 代码已加入 Microsoft 设备码授权、CurrentUser DPAPI 凭据、账号选择/移除、按需刷新和显式正版启动身份。Windows x64 / 原版 1.20.1 / Java 17 的 M1 本机 GUI 安装→标题→测试世界→退出码 0→重开后二次启动已实测。真实授权/在线会话、CPU预算和干净Windows仍按当轮验收证据区分，不以故障注入或预览冒充实机结果。

当前成品与限制见 [v0.1.0 验收和 Release 报告](RELEASE-V0.1.0.md)；[M2 总验收](archive/verification/ACCEPTANCE-M2-2026-11-03.md) 保留历史证据；另见 [接口统一与维护索引](INTERFACES.md) 和 [GitHub上传教程](GITHUB-UPLOAD.md)。

## 接手与维护入口

- [START-HERE](../agents/START-HERE.md) 与 brief：先恢复身份和真实工作树。
- [ROADMAP §2/§9](ROADMAP.md#2-当前基线)：main、候选、证据边界和当前接点；M5尚未整体完成。
- [ARCHITECTURE](ARCHITECTURE.md)、[INTERFACES](INTERFACES.md)、[COMPATIBILITY](COMPATIBILITY.md)：按本次切片读取，不先遍历历史。
- [Git流程](GIT-WORKFLOW.md)、[前端运行](../frontend/README.md)、[原生模式](../frontend/NATIVE-RUNBOOK.md)：具体命令。
- [W6证据](W6-INTEGRATION.md)、[旧Release](RELEASE-V0.1.0.md)、[历史索引](archive/README.md)：只查需要的SHA/阶段。

统一验证入口为 `node scripts/check.mjs --scope repository|rust|frontend|native|all`（任选一个实际范围）；加 `--plan` 仅查看。CI 调用同一命令定义。模块切片如何选择范围与提交前快速检查见 Git 开发流程，不以脚本通过代替真实业务验收。

repository 范围包含当前导航链接/章节、归档哈希和协调工具回归；单独检查资料可运行 `node scripts/check-context.mjs`。检查只读，不扫描历史正文中的旧相对链接，不访问网络，也不自动修复档案。

Windows 原生验收先检查产物的完整性标签。当前开发工作区继承 Low 标签，直接运行其中的 exe 会以 Low 启动，与普通桌面发行环境不同。成功构建后，可用普通用户 PowerShell 执行 `pwsh -File scripts/stage-native.ps1 -SourceExe '本次构建的确切exe路径'`；没有 pwsh 时可使用 Windows PowerShell 的 `powershell.exe -File`，脚本同时兼容两者。工具创建默认安全属性的独立用户构建副本并验证 SHA-256，不修改源权限、不提权、不关闭用户软件、不启动程序。按输出路径运行并记录实际进程完整性与共存结果，不能将 Low 工作区失败直接外推为普通发行版失败。详细因果与限制见 NATIVE-COMPATIBILITY。

## 工程边界

业务调用：React → Gateway → Tauri 命令 → `ylmcl-app`；CLI 也调用 `ylmcl-app`，不通过子进程转接业务。壳处理系统与传输适配，不拥有第二套安装状态。

- `crates/ylmcl-core/`：版本、实例文档、安装/启动计划与参数规则。
- `crates/ylmcl-storage/`：校验、原子文件、安装事务与持久提交判据。
- `crates/ylmcl-download/`：下载、重试、源健康、缓存锁及 GC。
- `crates/ylmcl-orchestrator/`：安装编排、natives 发布与恢复、实例锁。
- `crates/ylmcl-contract/`：跨入口 DTO、错误和共享序列化。
- `crates/ylmcl-app/`：安装任务、元数据装配、Java/启动用例；任务结果的业务所有者。
- `crates/ylmcl-cli/`：参数、信号、输出和退出码。
- `frontend/src/`：页面、展示模型和 Gateway；`frontend/src-tauri/` 是独立 Cargo workspace。
- `fixtures/`：历史行为基准，来源与再生成说明见 [fixtures/README.md](../fixtures/README.md)。

具体依赖以各 Cargo.toml 为准；contract 目前复用 orchestrator 的事件类型，并非完全无业务依赖的协议包。无需为理想依赖图先重写已可复用的类型。

## 构建与检查

Windows x64：Rust/MSVC 工具链、C++ Build Tools 与 Windows SDK；原生壳另需 WebView2。前端需 Node ≥22.12 和 pnpm 11.25.0。首次下载依赖需要网络，已有缓存可使用以下离线命令。

在仓库根目录执行：

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline --locked -- -D warnings
cargo test --workspace --offline --locked -- --test-threads=1
cargo build --release -p ylmcl-cli --offline --locked
```

在 `frontend/` 执行：

```powershell
pnpm install --frozen-lockfile
pnpm test
pnpm run build
pnpm dev
```

浏览器预览地址 `http://127.0.0.1:1420`。原生构建命令自动锁定真实模式：

```powershell
pnpm native:build
```

preview/native 是构建时选择；连接失败不会退回 mock。原生步骤、环境限制及本轮 MSVC 调试记录错误的恢复命令见 [NATIVE-RUNBOOK.md](../frontend/NATIVE-RUNBOOK.md)。

CLI 用法：`cargo run -p ylmcl-cli --offline -- --help`。测试会写 `target/test-tmp`；真实安装、启动和恢复验收使用独立测试目录。

### CurseForge 本机配置

Windows 桌面版在「设置 → CurseForge」验证并保存 key，再到下载中心切换来源。CLI 也能配置同一个当前用户的 DPAPI 凭据；新机器需要单独配置。

```powershell
$curseForgeSecret = Read-Host 'CurseForge API key' -AsSecureString
[System.Net.NetworkCredential]::new('', $curseForgeSecret).Password | ylmcl-cli resources curseforge-key
ylmcl-cli resources search --source curseforge --category mod --search Sodium --json
```

开发和 CI 可按进程设置 `YLMCL_CURSEFORGE_API_KEY`，优先于本机配置。凭据不写入 Git、构建参数或制品。

## 实例、运行会话与互斥（R21）

数据目录由使用方显式给出（CLI 的 `--data-dir`，壳按便携/用户目录规则，也支持绝对路径 --data-dir=...）：

```text
<data>/instances/<稳定ID>/instance.json      # schema_version + 来源 + 组件 + Java + 离线身份
<data>/instances/<稳定ID>/game/              # 游戏内容；目录由 ID 派生，与显示名/版本 ID 无关
<data>/instances/<稳定ID>/game/.ylmcl/runtime/sessions/ # 共享运行会话记录
<data>/instances/<稳定ID>/game/.ylmcl/logs/     # 每次会话的 stdout/stderr
<data>/launcher.json                         # 选中的实例
```

常用命令：

```powershell
target\debug\ylmcl-cli.exe instance create --data-dir <DIR> --name <NAME> --version <VERSION> [--java <EXE>] [--player-name <NAME>] --json
target\debug\ylmcl-cli.exe instance list   --data-dir <DIR> --json
target\debug\ylmcl-cli.exe instance show   --data-dir <DIR> --id <ID>
target\debug\ylmcl-cli.exe instance rename --data-dir <DIR> --id <ID> --name <NEW>
target\debug\ylmcl-cli.exe instance select --data-dir <DIR> --id <ID>
target\debug\ylmcl-cli.exe instance install --data-dir <DIR> --id <ID> [--cache <DIR>]
target\debug\ylmcl-cli.exe instance launch --data-dir <DIR> --id <ID> [--wait] [--timeout <MS>]
target\debug\ylmcl-cli.exe instance sessions --data-dir <DIR> --id <ID> --json
target\debug\ylmcl-cli.exe sessions --game-dir <DIR> --json   # 旧式 ad-hoc launch 的会话
```

互斥与所有权：
- 同一 game 目录的安装、运行、改名共用一个 scope：game 根目录的 `.ylmcl-runtime.lock`（Windows 独占分享模式，Unix flock）+ 进程内登记；实例入口和旧 `--game-dir` 入口解析到同一把锁。冲突返回 `invalid_argument`，不排队、不覆盖。
- 实例文档里出现本 build 不能处理的组件（如 loader）或非 official 来源时，安装/启动明确拒绝，不静默按原版运行。
- 每次 launch 都有稳定的 `session_id`、`instance_id`、`pid`、`owner_pid`、日志位置和 `started/exited/terminated/lost` 状态；`--wait` 返回退出码。
- 重开启动器后，`started` 且 owner 已死的记录显示为 `lost`，并用独立探针报告游戏进程是否仍存活；无法确认时 `process_alive` 为 null 并拒绝改动实例。

残留与“结构保证 vs 实测侥幸”：
- `lost` 由 owner/进程探针推导，不重连进程句柄；owner PID 被系统复用时可能误判。启动器退出后无法取得被遗留进程的退出码。
- 外部强制结束与游戏自行退出都表现为子进程退出；终止原因目前只区分 `natural_exit`/`timeout`/`launcher_lost`。
- spawn 成功到会话文档落盘之间仍有一个极小崩溃窗口。
- 无法解析的会话记录会阻塞该 game 目录；本轮不提供强制结算命令，只能在确认无游戏进程后手动移走该记录。
- `.ylmcl-runtime.lock` 会留在 game 目录根部（避免 unlink 竞态），不含用户数据。
- 实例内 `versions/<version>` 仍是标准游戏内容布局；Windows 保留名版本的目录清洗尚未单独加固。
- 本轮真机为 1.8.9（Zulu 8）与 1.20.1（Zulu 17）；两个进程均完成资源加载，但未人工进入标题画面/测试世界，不据此声明 M1 完成。后续 M1-5 已完成标题/测试世界链，见 [2026-11-01 验收](archive/verification/ACCEPTANCE-2026-11-01.md)。
- 四类支持证据、命令与关键输出见 [R21 支持证据台账](archive/verification/SUPPORT-EVIDENCE-2026-10-30-R21.md)。`target/r21-evidence/` 是本轮本地证据目录，不属于源码或默认测试输入。

## 文档与本地产物

当前计划看 ROADMAP，具体审查结论看带日期的报告；LOG/NOTES 和 [R20 工程快照](archive/planning/ENGINEERING-R20-SNAPSHOT.md) 是历史证据。历史条目的 `file:line` 对照当时提交，不据此判断当前实现。

`target/`、前端构建目录、WebView 配置和 `.taste-skill/` 为忽略的本地产物。源码、锁文件、fixtures、资源来源说明与审查证据不作为垃圾删除；本地产物也可能含真实测试实例，不整目录清空。

源码贡献与公开上传准备见 [CONTRIBUTING.md](../CONTRIBUTING.md)。CI 配置覆盖 Rust、前端与独立原生壳；上传后首次远端运行结果仍需核对。
