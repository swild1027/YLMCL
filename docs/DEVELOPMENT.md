# 开发与验证

## 选择检查

从仓库根运行 `node scripts/check.mjs --scope <范围>`。追加 `--plan` 可查看实际命令和工作目录。

| 本次改动 | 范围或命令 | 覆盖 |
| --- | --- | --- |
| 规则、文档、仓库脚本 | `--scope repository` | Git、文档链接与档案、工具回归、Windows 工件暂存 |
| 单个 Rust 包内部行为 | `--scope rust --package ylmcl-core`（换成实际包名） | 该包的 fmt、nextest、doctest、Clippy |
| 根 Rust 跨包改动 | `--scope rust` | 根 workspace 全部包 |
| React 展示与选择 | `--scope frontend` | 前端测试及 preview 构建 |
| 桌面壳或原生接线 | `--scope native` | native 前端构建、独立 Tauri 格式、nextest 和 doctest |
| 浏览器交互、IPC 调用流程 | `--scope browser` | 独立 Vite 端口上的 preview 与 native IPC 桩回归 |
| 完整 CI 范围 | `--scope all` | repository、rust、frontend、native、真 JVM 兼容检查（JDK 17） |

改 wire 时按[接口索引](INTERFACES.md)查实际消费者，补跑相应范围。浏览器检查使用 frontend 锁文件中的 Playwright。在 frontend 执行 `pnpm exec playwright install chromium` 准备浏览器；如需复用外部安装，可设置 `PLAYWRIGHT_MODULE` 和 `BROWSER_EXECUTABLE`。

### Rust 测试与诊断

`--scope rust` 和 `--scope native` 默认用 [cargo-nextest](https://nexte.st/docs/installation/pre-built-binaries/) 执行单元和集成测试；安装后用 `cargo nextest --version` 验证，CI 固定 `0.9.152`。在根目录可用 `cargo nextest run --locked -p ylmcl-core --test launch_plan` 单跑启动计划测试。独立 Tauri 工作区由检查脚本显式加载同一份 [.config/nextest.toml](../.config/nextest.toml)。

默认并发 4、零重试；慢用例在 60 秒开始报告、5 分钟终止。若用例争用同一目录、端口或外部资源，先确认冲突，再做隔离或按组限流，不用重试掩盖抖动。两个工作区各写 `target/nextest/default/junit.xml`，CI 保留报告。Nextest 不运行 doctest，检查脚本继续用 `cargo test --doc`；真实 JVM、故障注入和 Windows 真窗仍走原验收入口。

### Rust 依赖审计

CI 独立运行 [cargo-deny](https://embarkstudios.github.io/cargo-deny/cli/index.html)，固定 `0.22.3`。根工作区和 Tauri 分别用自己的锁文件，共用 [deny.toml](../deny.toml)；按 Windows x64 MSVC 目标解析，含可选 features。它不是本地编译或测试的前置依赖。安装后可以在仓根重跑：

```powershell
cargo deny --locked --config deny.toml --manifest-path Cargo.toml check advisories bans sources
cargo deny --locked --config deny.toml --manifest-path frontend/src-tauri/Cargo.toml check advisories bans sources
```

CI 阻断未批准的 registry 和 Git 来源；重复版本只告警。RustSec 结果先单独报告，不忽略任何公告，也不让已有发现阻断不相关变更。许可证暂做清单，不代替分发许可判断：将上述命令的 `check advisories bans sources` 换成 `list --format json --layout crate` 即可分别导出两边清单。

### 可选开发工具

| 工具 | 什么时候用 |
| --- | --- |
| `jq` | 一次性筛选 JSON 字段，不代替 `fd` 找路径或 `rg` 查文本，不是构建或 CI 依赖。Windows 可按 [jq 官方说明](https://jqlang.org/download/#windows)执行 `winget install --id jqlang.jq --exact --source winget`。安装后开新终端检查 `jq --version`；实例如 `cargo metadata --locked --no-deps --format-version 1 \| jq -r '.packages[].name'`。没有 `jq` 时，PowerShell 可用 `ConvertFrom-Json`。 |

要单独对照 React Compiler，在 `frontend/` 运行 `node tests/react-compiler-performance.mjs`。它用相同的启动历史组件、输入和 Chromium，对比启用正式配置与不启用编译器时的重复计算，并核对 DOM 和选中记录。时间仅用于同机观察，不是整机性能指标。

## 命令失败排查

先看**哪一步**失败，再决定是否重跑。下面是本仓 Windows 会话中出现过的几类情况：

| 现象 | 下一步 |
| --- | --- |
| `rg` 没输出，或报 `os error 123` | 在本仓根目录用 `rg -l -g 'Native*.tsx' 'NativeInstance' frontend/src/pages`。普通搜索退出 0 是命中，1 是无匹配，2 是错误（如路径无效）。多个筛选用多个 `-g`，不要把无匹配当环境故障。 |
| `ParserError`、空管道或命令过长 | 命令尚未执行。PowerShell 中先用变量接住 `foreach` 的结果，再用管道；长探针写入单独的脚本，用文件参数运行，不在 JS、PowerShell、Python 三层拼接引号。 |
| `python` 或 `py` 不可用 | `Get-Command python -All` 看到路径不代表解释器可用，先验 `--version`。已装 uv 时，可用 `$pythonExe = uv python find` 取得真实解释器，再用 `& $pythonExe --version` 核实。 |
| Serena 能查 TS，查 Rust 却提示只有 typescript | 核对[项目语言配置](../.serena/project.yml)和 `rust-analyzer --version`；若旧服务仍报原语言列表，用新 Serena 进程加载该工作树。不要为单次查询重装工具链。 |
| 工具报参数无效、进程 ID 未知或补丁不匹配 | 按当前工具签名纠正参数（列出文件符号用 overview，不给查找符号接口传空名字）。只对仍在运行的命令使用它返回的会话 ID；补丁不匹配先重读文件与差异，不强行覆盖。 |
| 浏览器检查提示缺依赖或无法启动 | 在 `frontend/` 执行 `pnpm install --frozen-lockfile`；只跑无头回归可用 `pnpm exec playwright install chromium --only-shell`。显式指定了外部模块或浏览器时按报错检查该路径。入口先实启一次，失败不派发用例；已启动后的用例断言仍按原样报告。 |

## 共用诊断收集位置

并行体验新旧 Windows 启动器时，运行 `pwsh -NoProfile -File scripts/collect-ylmcl-diagnostics.ps1`。它按实际运行进程的资料目录分组，把有时间戳的结构化快照写到本机工作区 `lab/diagnostics/captures/`；旧窗口可以继续运行。同一资料目录的多个窗口只收集一份任务/启动状态。已退出的窗口可指定 `-DataDirectory "<资料目录>"` 补收；开发验收的截图和构建日志归到 `lab/diagnostics/runs/` 或在其中保留证据索引，不进 Git。

快照只含启动标记、扫描计数、下载状态和启动阶段；不采集账号凭据、启动命令、下载地址、游戏控制台原文和世界文件。脚本按需运行，不启动后台轮询，不改变不同版本各自使用的资料目录或原始日志。需要更具体的错误时，按快照的资料目录、任务和实例编号定位原始现场。

## 界面中的按需说明

玩家端和可选服主套件共用[操作提示](../frontend/src/lib/actionHints.ts)，不互相依赖业务页面。遇到容易选错的策略或用途相近的按钮，提示写清「什么时候用」「与旁边的选项有何不同」或「会不会改变现有数据」，不要换个说法重复按钮名。普通保存、取消、搜索不必配解释；停服、覆盖等重要后果仍放在页面或确认框里，不能只靠悬停才看得到。

## 安装与运行

普通开发只需要此仓库的 `main` 和下列系统工具，不需要服主的配置、某台电脑上的工作树副本、QA 目录或签名私钥。大型私有样本、人工验收及分发签名是可选的独立验证。其他工作树和长期保留的本机工件放在仓外；不要把旧 checkout 复制进源码目录。

Windows 原生构建需要 Rust 1.89+（MSVC 工具链，以锁定依赖要求为准）、C++ Build Tools、Windows SDK 和 WebView2。Node 与 pnpm 版本见 [frontend/package.json](../frontend/package.json)。在 `frontend/` 执行一次 `pnpm install --frozen-lockfile` 后，依目标选择命令。

| 目标 | 命令与位置 |
| --- | --- |
| 浏览器预览 | `pnpm dev`（frontend） |
| 原生开发窗口，使用 Vite devUrl | `pnpm native:dev`（frontend） |
| 内嵌前端的 Windows 可执行文件 | `pnpm native:build`（frontend，Tauri 自动构建 native 前端） |
| CLI release | `cargo build --release -p ylmcl-cli --locked`（仓库根） |

### 下载收尾与旧版路径回归

资源复用用 `registered_root_supplies_verified_assets_without_a_material_index` 从公开实例服务验证；`cargo test --locked -p ylmcl-download --test asset_routes` 验证双来源请求选择、保留断点、备用源缺失、损坏供体和越界目录。额外的 `compare_a_suddenly_slow_last_asset -- --ignored --nocapture` 只对照受控慢源，不当作公网测速。编排层 `verification_hands_off_an_inflight_cache_only_request_without_waiting_for_its_body` 用门控验证“验盘未完就开始获取，响应未完也能交接”。

Fabulously Optimized 5.2.8 的原始 MRPACK 带显式 ZIP 目录；目录可解压，但不应进入修复材料的文件指纹表。回归保留目录及普通配置文件，不以删除用户归档中的目录来绕开错误。

`cargo test --locked -p ylmcl-orchestrator --test install_orchestrator ready_paths_stage_before` 用回环服务扣住一个响应，先验其他路径已暂存、尚未发布，再验最终内容和无缓存修复。不按绝对耗时判断。
如有本机已安装的 `map_to_resources` 样本，可把 `YLMCL_REPLAY_ASSET_INDEX` 指向其 `assets/indexes/*.json`，执行 `cargo test --locked -p ylmcl-orchestrator --test install_orchestrator replay_local_legacy -- --ignored --nocapture`。只读索引及相邻对象，在临时目录重放；检验每份内容的请求数、放行最后一个对象之前的就绪路径及最终逐文件 SHA-1。这不是公网测速或游戏窗口验收。

## Windows 原生验收

源工作区可能带 Low 标签。用 `pwsh -File scripts/stage-native.ps1 -SourceExe '<本次 exe 的绝对路径>'` 暂存同字节普通用户副本，核对 SHA、前端来源和实际进程令牌。完整性检查见 `scripts/windows-integrity.cs`，已知环境问题按需查[失败事实](../agents/FAILURES.md)。

Vite 开发壳与内嵌前端的可执行文件分开验证。用隔离的数据与 WebView profile 记录真实窗口和业务结果；浏览器 IPC 桩不替代原生验收。游戏窗口由用户手动操作。保留用户覆盖层与系统安全设置。

## 构建服主套件的权限查询插件

`node scripts/build-permission-bridge.mjs <JDK21目录> <Spigot-shaded-api.jar> <LuckPerms-api.jar> <输出.jar>` 只编译仓内的查询插件。脚本会核对两份编译 API 的 SHA-256。实际运行的 Paper 与 LuckPerms 提供依赖。编译输入为 [Spigot 1.21.1 build 54](https://hub.spigotmc.org/nexus/content/repositories/snapshots/org/spigotmc/spigot-api/1.21.1-R0.1-SNAPSHOT/spigot-api-1.21.1-R0.1-20241022.152140-54-shaded.jar) 和 [LuckPerms API 5.4](https://repo.maven.apache.org/maven2/net/luckperms/api/5.4/api-5.4.jar)。

用同一信任公钥构建 Windows 宿主，然后运行 `cargo build --release --locked -p ylmcl-server-suite`。签名包的四个输入及安装协议见[套件接口](INTERFACES.md#可选服主控制台)。真窗回归可组合 `--terminal-regression --config-backup-regression --duty-regression`，并通过 `YLMCL_TEST_FIXTURE_JAVA` 指向含 javac 的 Java。上述自动用例只在新建的测试目录写入。

## 双端真窗回归

双端环境工具有单独的[签名真窗回归](../scripts/dual-upgrade-window.mjs)。准备与宿主公钥匹配的套件，传入三个绝对路径（宿主、套件 ZIP、仓外测试父目录）：

```powershell
node scripts/server-suite-window-smoke.mjs $desktopExe $signedSuiteZip $qaDirectory --workspace-home-only --dual-upgrade
```

用例新建隔离资料，验证服主发布声明、旧草稿冲突、玩家粘贴核对、无公开来源的配方、截图二进制传递及启动前失败证据。宽窄两档截图留在输出的临时目录。无需真实游戏账号、私服或服务器 JVM；这组用例不证明实际进世界。

## 工作树维护

`node scripts/workspace-hygiene.mjs` 默认输出只读清单。实际清理遵守[数据与 Git 边界](../AGENTS.md#数据与-git)。本地提交步骤见[参与开发](../CONTRIBUTING.md)。

## Java 下载选源

Windows x64 自动补装 Java（玩家启动、加载器安装器、服主建服）优先沿用可用的本机运行时。需要联网时，Temurin 发布包在 GitHub 与清华、科大、南阳理工镜像间比较，Azul Zulu 的正式版也可作为独立候选。启动器并行抽样 ZIP 正文，每条样本最多 64 KiB、等待最多 4 秒，按估计完成时间排序，完整包只顺序下载。HTTP 探活不是验证；Temurin 以 Adoptium 的大小与 SHA-256 为准，Zulu 以官方 SHA-256 为准，并用已测线路确认实际字节长度。断点和缓存按 SHA-256 区分发行包。手动选定具体发行版，只在同一文件的线路间切换，不改发行版。

常规 Java 测试：`cargo nextest run --locked -p ylmcl-app --lib java`。显式联网验收（临时独立资料、实际下载、探测并执行 Windows Java 8）：`cargo test --locked -p ylmcl-app --lib java_install::tests::public_catalog_installs_java8 -- --ignored --exact --nocapture`。测速仅反映当前网络，镜像没同步时保留原站；不要把目录页、旧版 Oracle JDK 或 Linux 软件仓库当 Windows ZIP 的备用线路。

### 提交与任务恢复边界

`cargo test --locked -p ylmcl-app --features fault-lab --test app_service task_commit_boundary::process_death_between -- --nocapture` 用隔离目录和子进程硬退出比较 marker 已写但未提交、已提交未通知、事务清理后未通知。重开同时查任务和实例；只有未提交分支允许继续。此故障钩子只用于 debug 验证，不在发行版启用。服主的对应检查是 `cargo test --locked -p ylmcl-server-suite lost_reply_or_interrupted`：已知回执可重读，有意图但不知结果的副作用不得重复执行。

## 启动兼容回归

根 Rust 检查覆盖加载器、版本继承、旧式参数和原生库分类。另把 `YLMCL_COMPAT_JDK` 指向本机 JDK 17，运行 `node scripts/check.mjs --scope launch`：十种分发适配器通过公开导入、安装与启动入口，真实 JVM 读取资产索引、核对工作目录并正常退出。测试游戏由源码编译，元数据和下载从回环提供；不需要账号或私有整合包，也不把夹具当 Minecraft。新增分发格式时同步扩展矩阵。Windows CI 单独执行此项。版本、加载器或 JVM 的实物故障还须以对应真实组合的隔离副本再验，记录阶段和退出结果，不写用户世界。

封面是这条矩阵的独立展示断言，不是开服或启动的前置条件。十种格式各保留无图样本，再用相同格式导入有图样本（共 20 次测试 JVM）。ZIP 使用包图标或显式实例图标；FTB 用清单文件，Solder 用组件，ATLauncher 用带校验的配置 ZIP。无图组放入仅设置背景的 PackMenu 场景，断言它不能作为版本封面读取；有图组按正式接口读回图片字节。下载中心另按平台和项目 ID 复用项目图；旧实例按已浏览目录的名称和游戏版本匹配，仅用于显示。跨平台同名时优先用户设置的目录来源，仍有歧义就用默认图；不作为安装、更新或联机判断的依据。「实例详情 → 个性化 → 图标」可自选 PNG、JPEG、WebP、GIF 或恢复自动，不改游戏内主菜单。

- **打包格式轴：** Modrinth、CurseForge、Prism/MultiMC、HMCL、MCBBS、packwiz、FTB、Technic Solder、ATLauncher、完整客户端 ZIP。样本走相同的受控游戏负载，以便故障能归因到具体适配器；不暗示支持每家格式的所有扩展字段。[样本与断言](../crates/ylmcl-app/tests/support/pack_launch_matrix.rs)
- **游戏版本轴：** 另跑[安装规划对照](../crates/ylmcl-core/tests/install_plan_parity.rs)、[启动规划对照](../crates/ylmcl-core/tests/launch_plan.rs)与[classpath 回归](../crates/ylmcl-core/tests/classpath.rs)。不通过刷新整份 golden 来掩盖常见版本的变化。
- **真机轴：** 记录客户端版本、加载器、Java 大版本、实际达到的画面、退出码、是否带原包 Mod。只跑加载器就写“仅加载器”；加载画面、主菜单、进入世界分别记录。使用新数据目录和仓外游戏副本，不拿用户存档做测试。

实际实例使用同一个公开入口复测。下例中的游戏根和数据目录都必须是**测试副本**；不要指向日常游戏根。先用 `versions add` 的回执确认实例 ID，再运行：

```powershell
& $builtCli versions add --data-dir $qaData --path $copiedGameRoot --json
& $builtCli instance launch --data-dir $qaData --id $testInstanceId --wait --timeout 900000 --json
```

加载器数、Java 大版本、实际场景由画面和游戏日志交叉核对；正常关窗后再核对退出码、`timed_out` 和同一次会话。隔离老包时应一并复制其已验证的共享原生库和资源缓存：有些 Mod 会在缓存缺失时自行同步资源。不能把测试副本漏复制材料或测试期限届满记作原实例启动失败，也不能把渲染库初始化当作进入主菜单。
