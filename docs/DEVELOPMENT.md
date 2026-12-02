# 开发与验证

## 选择检查

从仓库根运行 `node scripts/check.mjs --scope <范围>`。追加 `--plan` 可查看实际命令和工作目录。

| 本次改动 | 范围或命令 | 覆盖 |
| --- | --- | --- |
| 规则、文档、仓库脚本 | `--scope repository` | Git、文档链接与档案、工具回归、Windows 工件暂存 |
| 单个 Rust 包内部行为 | `--scope rust --package ylmcl-core`（换成实际包名） | 该包的 fmt、测试、Clippy |
| 根 Rust 跨包改动 | `--scope rust` | 根 workspace 全部包 |
| React 展示与选择 | `--scope frontend` | 前端测试及 preview 构建 |
| 桌面壳或原生接线 | `--scope native` | native 前端构建、独立 Tauri 格式、单测及集成测试 |
| 浏览器交互、IPC 调用流程 | `--scope browser` | 独立 Vite 端口上的 preview 与 native IPC 桩回归 |
| 完整 CI 范围 | `--scope all` | repository、rust、frontend、native |

改 wire 时按[接口索引](INTERFACES.md)查实际消费者，补跑相应范围。迭代单个 Rust 用例可直接运行 `cargo test --locked -p <包名> <测试名>`。浏览器检查使用 frontend 锁文件中的 Playwright。在 frontend 执行 `pnpm exec playwright install chromium` 准备浏览器；如需复用外部安装，可设置 `PLAYWRIGHT_MODULE` 和 `BROWSER_EXECUTABLE`。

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

## Windows 原生验收

源工作区可能带 Low 标签。用 `pwsh -File scripts/stage-native.ps1 -SourceExe '<本次 exe 的绝对路径>'` 暂存同字节普通用户副本，核对 SHA、前端来源和实际进程令牌。完整性检查见 `scripts/windows-integrity.cs`，已知环境问题按需查[失败事实](../agents/FAILURES.md)。

Vite 开发壳与内嵌前端的可执行文件分开验证。用隔离的数据与 WebView profile 记录真实窗口和业务结果；浏览器 IPC 桩不替代原生验收。游戏窗口由用户手动操作。保留用户覆盖层与系统安全设置。

## 构建服主套件的权限查询插件

`node scripts/build-permission-bridge.mjs <JDK21目录> <Spigot-shaded-api.jar> <LuckPerms-api.jar> <输出.jar>` 只编译仓内的查询插件。脚本会核对两份编译 API 的 SHA-256。实际运行的 Paper 与 LuckPerms 提供依赖。编译输入为 [Spigot 1.21.1 build 54](https://hub.spigotmc.org/nexus/content/repositories/snapshots/org/spigotmc/spigot-api/1.21.1-R0.1-SNAPSHOT/spigot-api-1.21.1-R0.1-20241022.152140-54-shaded.jar) 和 [LuckPerms API 5.4](https://repo.maven.apache.org/maven2/net/luckperms/api/5.4/api-5.4.jar)。

用同一信任公钥构建 Windows 宿主，然后运行 `cargo build --release --locked -p ylmcl-server-suite`。签名包的四个输入及安装协议见[套件接口](INTERFACES.md#可选服主控制台)。真窗回归可组合 `--terminal-regression --config-backup-regression --duty-regression`，并通过 `YLMCL_TEST_FIXTURE_JAVA` 指向含 javac 的 Java。上述自动用例只在新建的测试目录写入。

## 工作树维护

`node scripts/workspace-hygiene.mjs` 默认输出只读清单。实际清理遵守[数据与 Git 边界](../AGENTS.md#数据与-git)。本地提交步骤见[参与开发](../CONTRIBUTING.md)。
