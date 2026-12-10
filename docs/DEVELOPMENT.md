# 开发与验证

## 干净检出：Windows x64

安装 Visual Studio C++ Build Tools（MSVC 与 Windows SDK）、Rust **1.100.0**、Node **24** 和 pnpm **11.25.0**。GPUI 与根工作区不要求 Node 编译前端；Node 用于工程检查和回放脚本。Tauri 兼容入口额外需要 WebView2。首次恢复锁定依赖需要网络或已填充的本地包缓存，不需要项目作者的本机目录、账号或签名私钥。

```powershell
rustup toolchain install 1.100.0 --profile minimal --component rustfmt --component clippy
rustup override set 1.100.0
cargo build --locked --workspace
cargo build --locked --manifest-path desktop-gpui/Cargo.toml --bin ylmcl-gpui
cargo test --locked --manifest-path desktop-gpui/Cargo.toml --features ui-replay
```

可用 [Windows Release 构建脚本](../scripts/gpui/build-windows-release.ps1) 将 GPUI 主程序与最小会话监控器一同写入新的仓外目录。它不签名、不上传；`-Preview` 为隔离试用增加同目录资料标记。构建可重复执行，不等于已经证明跨机器产物逐字节相同。

需要验证 Tauri 时，在 `frontend/` 执行 `pnpm install --frozen-lockfile` 与 `pnpm build:native`，再从根目录执行 `cargo test --locked --manifest-path frontend/src-tauri/Cargo.toml`。根测试使用 Nextest；`node scripts/prepare-test-fixtures.mjs` 会按锁定校验值取得未跟踪的上游测试包。真实 JVM 矩阵还需外部 JDK；签名套件的真窗验收另有独立入口。

## 选择检查

`node scripts/check.mjs --scope <范围> --plan` 输出真实目录和命令；删除 `--plan` 执行。[CI 工作流](../.github/workflows/check.yml)是自动门禁的权威来源。`--scope all` 是本机组合，不代替真窗或实物验收。检查锁定依赖以及实际修改的入口；涉及 wire 时见[接口索引](INTERFACES.md)。

| 范围 | 用途 |
| --- | --- |
| `repository` / `architecture` | 文档和 Git；Cargo 边界和共享层的诊断输出 |
| `rust` / `rust --package <包名>` | 根 Rust；可缩小到一个包 |
| `frontend` / `native` / `browser` | 预览、独立 Tauri、浏览器交互分别运行 |
| `launch` | 启动计划与真实测试 JVM |

### Rust 测试与诊断

本地按 [CI](../.github/workflows/check.yml)安装 Nextest；并发和时限由 [.config/nextest.toml](../.config/nextest.toml)配置。用例共享资源造成不稳定时，先隔离资源，不用重试掩盖。

### Rust 依赖审计

[deny.toml](../deny.toml)定义依赖策略，CI 区分来源门禁与公告报告。发布许可仍需仓库所有者判断。

## 命令失败排查

先区分工具未能执行、命令未命中和业务断言失败。浏览器不能启动时，先在 `frontend/` 用 `pnpm install --frozen-lockfile` 安装依赖，再按 CI 安装 Chromium。

## 安装与运行

原生 Windows 构建使用 MSVC Rust 工具链、C++ Build Tools、Windows SDK 和 WebView2。前端工具版本和命令以 [package.json](../frontend/package.json) 为准；在 `frontend/` 执行锁定安装。需要私服、分发密钥或真的游戏时单独准备隔离验收资料。

## Windows 原生验收

源工作区在 Low 完整性标签下时，[暂存工具](../scripts/stage-native.ps1)能准备同字节的普通用户副本。分开验 devUrl 与内嵌前端；浏览器 IPC 桩不替代原生入口。见[原生验收分层](UI-VERIFICATION.md)。

## 构建服主套件的权限查询插件

[构建入口](../scripts/build-permission-bridge.mjs)需要 JDK 21、Spigot shaded API 和 LuckPerms API；脚本核对编译输入的 SHA-256。运行依赖由 Paper 和 LuckPerms 提供。套件通过[签名打包入口](../scripts/pack-server-suite.mjs)生成，验收宿主应信任对应公钥，不使用发布私钥。

## 双端真窗回归

[签名套件真窗入口](../scripts/server-suite-window-smoke.mjs)接受宿主、签名 ZIP 和仓外临时测试父目录。其 `--dual-upgrade` 走两个工作台，但不证明真实服 JVM 或进世界。

## 工作树维护

`node scripts/brief.mjs` 输出树、分支、脏文件和交接位置；需要正文时传 `--handoff`。[工作区整理和 GitHub 源码](WORKSPACE.md)列出预览／清理命令、工具存放位置和独立源码导出方法。

## 启动兼容回归

设置 `YLMCL_COMPAT_JDK` 为本机 JDK 17，再运行 `node scripts/check.mjs --scope launch`。各受控格式与封面断言以[测试矩阵](../crates/ylmcl-app/tests/support/pack_launch_matrix.rs)为准。夹具使用真实 JVM，不代表进了 Minecraft 世界。

真实旧包或加载器回归用同一公开入口和测试副本：

~~~powershell
& $builtCli versions add --data-dir $qaData --path $copiedGameRoot --json
& $builtCli instance launch --data-dir $qaData --id $testInstanceId --wait --timeout 900000 --json
~~~

记录客户端、加载器、Java、实际达到的阶段和退出码。先确认测试副本具备合法共享资源和库；不要把缺件、超时或渲染初始化误判为真实实例兼容结论。
