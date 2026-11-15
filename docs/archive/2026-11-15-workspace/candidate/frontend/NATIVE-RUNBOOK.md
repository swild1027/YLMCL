# Windows 原生基线与 Gateway 接入

本文件保留构建方法及分项验收来源。当前基线、候选与未验项统一见 [ROADMAP](../docs/ROADMAP.md#2-当前基线)。R19/R20结果是历史证据，独立审查见 [2026-10-30 总体验收](../docs/archive/verification/ACCEPTANCE-2026-10-30.md)，不能外推到新候选。

## 干净环境

在 frontend/ 执行。Node >=22.12，固定 pnpm 11.25.0；本机验证环境 Node 24.22.1、Rust/Cargo 1.99.1、Windows x64、MSVC Community 2026、WebView2 156。安装 Rust MSVC 工具链、C++ Build Tools/Windows SDK 与 WebView2 Runtime 后：

```powershell
npm install --global pnpm@11.25.0
pnpm install --frozen-lockfile
pnpm test
pnpm run build
pnpm native:build
.\src-tauri\target\release\ylmcl-desktop.exe
```

pnpm-lock.yaml 与 src-tauri/Cargo.lock 分别约束 JS 与 Rust 依赖。原生顶层四个 Tauri 包固定精确版本。首次依赖下载需要网络；代理问题可在当前 PowerShell 临时设置 `$env:CARGO_HTTP_MULTIPLEXING='false'` 后重试，不改全局 Cargo 配置。开发窗口用 `pnpm native:dev`，由壳启动 Vite；已有1420端口服务时先关闭它，避免 strictPort 冲突。

快速检查嵌入生产资源的 debug 二进制：先 `pnpm run build:native`，再 `cargo build --manifest-path src-tauri/Cargo.toml --features custom-protocol --locked`，运行 `src-tauri/target/debug/ylmcl-desktop.exe`。它与浏览器预览是两个验收对象。

可选下载恢复：Cargo已生成锁文件、默认下载地址停滞但标准官方`.crate`地址可访问时，用Python >=3.11运行 `python scripts/cache-native-deps.py`，再加`--offline --locked`构建。脚本只补Cargo缓存，按锁文件逐包核对SHA-256，不改全局源或TLS验证，不属于产品运行时。标准构建不依赖Python。

## 模式与边界

- pnpm dev / pnpm build 是 preview；pnpm native:dev / pnpm native:build 的 hook 强制 mode=native。编译期 __YLMCL_NATIVE__ 是唯一选择点，不需要 .env；IPC 失败不回退。
- NativeWorkspace/NativeInstances → 固定实例 Gateway → 壳薄适配 → 同一 AppService；NativeRuntime 观察会话，不拥有 Child；NativeConnection 观察任务与 Channel。
- NativePlayer 复用 WebGL 人物；本地皮肤经 nativeAppearanceGateway 和 AppService 按账号/实例持久化，不再存入 preview store。PNG 仅改变启动器本地外观，不冒充官方上传。
- 原生窗口接受一个本地 .mrpack 拖放，导入成功后选择新实例并进入安装任务；无 mock 回退。创建/配置/选择/安装/启动读取真实实例；Java 自动下载、备份/资源管理仍按 ROADMAP，不把 preview 记录迁成安装事实。
- 关闭窗口等待安装取消或提交收尾；已运行游戏默认继续。运行任务的权威结果在 app，页面卸载只释放订阅。
- 默认便携/用户目录策略不变。可用绝对路径 --data-dir=...、--webview-data-dir=... 验证隔离数据；相对路径拒绝。
- M1本机流程的历史来源见 [M1 集成记录](../docs/archive/verification/M1-INTEGRATION-2026-10-30.md)。当前产物与限制见ROADMAP；旧环境变量命令不再是当前构建前提。

## 分项证据

前端测试、生产构建、原生编译与实际窗口各自记录；浏览器截图、类型检查、mock传输测试不证明原生运行或真实业务接通。当前构建结果以本轮交付记录为准，未完成项不升级为“已验证”。

## 2026-10-30 R19 真机结果（历史快照）

| 验收对象 | 本轮结果 |
| --- | --- |
| 前端回归 | 39 passed / 0 failed / 0 skipped |
| 生产前端 | native模式TypeScript检查及Vite build exit0；preview构建此前也通过 |
| 原生编译 | cargo build --manifest-path src-tauri/Cargo.toml --release --features custom-protocol --offline --locked exit0 |
| 实际窗口 | release exe显示http://tauri.localhost/真实安装服务，Windows原生UIA与截图确认 |
| 真实四命令 | list_versions返回921项；start_install返回job-1793337240564-0；status首次running、后failed（测试版本不在目录）；cancel对已结束任务返回未受理 |

本次测试版本为0.0-native-smoke，目录限定在frontend/test-results/native-smoke。只证明原生IPC与共享AppService的状态/错误闭环，不证明完整Minecraft安装成功，也未验证“运行中取消已受理”。当前使用手动status查询，尚未连接Tauri Channel事件流；实例/账号/设置的真实页面仓库未接，暂停/恢复/资源安装不可用；不增加游戏启动、授权或服务端页面。

本机故障对照：Windows应用错误记录包含GPP64.dll（GamePPSDK 1.2.1621.819，0xc0000005）。经用户明确授权临时结束GamePPLite/GPPPlatform后，release窗口及四命令运行通过。未修改系统安全设置或服务启动类型；叠加层兼容性仍未解决，重新开启后的行为未验证。此前debug启动出现栈溢出，尚不宣称debug开发窗口验收通过。

受限执行环境的默认WebView目录出现拒绝访问，本次显式使用工作区缓存目录。可复现启动方式：

```powershell
$nativeWebViewProfile = Join-Path (Get-Location).Path '.native-release-webview'
.\src-tauri\target\release\ylmcl-desktop.exe "--webview-data-dir=$nativeWebViewProfile"
```

参数必须是绝对路径，也可显式设置YLMCL_WEBVIEW_DATA_DIR；未设置时仍遵循Tauri默认用户目录，不做静默目录回退。两个开发缓存目录均已忽略。原生任务截图保存在本轮visualizations目录的native-real-task.png。

## R20 独立检查与 MSVC 恢复参数

本轮前端测试为 39 passed / 0 failed / 0 skipped，preview/native 生产构建均 exit 0，壳 `cargo check --offline --locked` exit 0。未重新运行 release 窗口，也未认证真实 Channel、完整 GUI 安装或运行中取消。

本机首次检查 ring 遇到 MSVC D8050（调试记录失败）。在仓库根目录，使用当前进程临时环境后通过检查；不修改全局系统配置或项目编译配置。以下环境设置两项合用已验证，未区分哪一项单独解决：

```powershell
New-Item -ItemType Directory -Force target/acceptance-tmp | Out-Null
$env:TMP = Join-Path (Get-Location).Path 'target/acceptance-tmp'
$env:TEMP = $env:TMP
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_PROFILE_TEST_DEBUG = '0'
cargo test --workspace --offline --locked -- --test-threads=1
cargo check --manifest-path frontend/src-tauri/Cargo.toml --offline --locked
```

这组检查关闭调试信息，不证明带调试信息的原生 dev 窗口可正常运行。关闭当前终端即可恢复这些临时环境变量。
