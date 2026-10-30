# Windows 原生基线与 Gateway 接入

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

快速检查嵌入生产资源的 debug 二进制：先 `pnpm run build`，再 `cargo build --manifest-path src-tauri/Cargo.toml --features custom-protocol --locked`，运行 `src-tauri/target/debug/ylmcl-desktop.exe`。它与浏览器预览是两个验收对象。

可选下载恢复：Cargo已生成锁文件、默认下载地址停滞但标准官方`.crate`地址可访问时，用Python >=3.11运行 `python scripts/cache-native-deps.py`，再加`--offline --locked`构建。脚本只补Cargo缓存，按锁文件逐包核对SHA-256，不改全局源或TLS验证，不属于产品运行时。标准构建不依赖Python。

## 模式与边界

- .env 显式设定 preview，保留既有主题/人物/交互。createPreviewGateway 是演示实现，所有演示操作仍有标识。
- 真模式构建：`$env:VITE_GATEWAY_MODE='native'` 后 `pnpm native:build`。切回预览可移除该环境变量并重建。未知模式拒绝启动；连接失败不会选择preview。
- runtimeGateway.ts 是唯一模式选择入口。既有页面不直接引用预览单例，native 模式不渲染示例业务页面。暂停、恢复、资源安装、游戏启动、授权均不制造成功。
- tauriGateway.ts 根据 ylmcl-contract/commands.rs 提供四个明确的 DesktopTransport 方法：listVersions/startInstall/cancel/status。测试替身仅用于测试；生产 nativeTransport 通过固定命令名 invoke，不提供任意命令执行接口。
- UI实例/账号/设置模型不是四命令DTO；尚缺这些应用服务时，native页面适配器明确不可用，不拿版本目录冒充已安装实例，不生成任务ID或状态。
- Rust 壳现已直接持有 AppService，由四个窄命令转发契约DTO；不复制安装逻辑、不启动CLI子进程。只有实际从原生窗口成功取得真实任务状态，才记录业务接通。

## 分项证据

前端测试、生产构建、原生编译与实际窗口各自记录；浏览器截图、类型检查、mock传输测试不证明原生运行或真实业务接通。当前构建结果以本轮交付记录为准，未完成项不升级为“已验证”。

## 2026-10-30 验收结果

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
