# Windows 宿主与覆盖层兼容性（2026-11-03）

本轮：gpt-reviewer；基线 288f120 + 共享工作树。保留 GamePP 运行，不改系统/第三方配置，不通过增加栈或吞掉访问冲突宣称修复。此文是故障证据与启动选项说明，阶段仍在 ROADMAP。

**续查结论优先看文末：已证明当前工作区继承的 Low 完整性标签是本机可复现的差异触发条件；同字节程序在正常 Medium 环境可与 GPP64 同进程运行。前半部分保留上一轮仅有隔离方案时的证据，不能继续把其默认失败外推为普通发行环境必现。**

## 已定位的故障链

旧交接产物 SHA-256 `b84a6e5afc3f602f30ce48611d6e81881d187b7ecacaa8637d327aa062c1d997` 在普通启动时白屏后退出。

用 Microsoft DbgEng 20260319.1511.0 读取本机两份 PID 30540 转储：

- 第一份：异常 `0xc0000005`，`GPP64.dll+0x9abb6` 指令 `mov eax,[rdi]`，RDI=0。展开栈含 GPP64 初始化、Windows DLL 加载、窗口消息取得路径。不是根据模块名推断，而是转储中的实际空指针与展开栈。
- 第二份：同一主线程的异常分发/GPP64/临界区路径重复出现，随后 stderr 的主线程栈溢出。不能把这条后续症状认作 Rust 业务递归，也不能认为继续加大栈能修好首次空指针。
- 产品已设 8 MiB 栈；原交接版 PID 36944 本轮复现 exit `-1073741819`。仅为此子进程加 `--disable-gpu` 的 PID 53536 同样失败，故未加入 GPU workaround。

GPP64 无私有符号；启动器 release 已 strip，系统部分名称也只有导出近邻。记录地址/模块/重入链，不把启动器栈上的最近导出名误认作真实函数。尚未确定 GamePP 内部哪个字段为何未初始化。

GamePP 有高完整性进程、启动器普通权限，日志有 IPC 错误5；但普通权限探针可打开其中同名信号量。权限差异只能作为线索，不能认作完整原因或要求所有用户管理员运行。

## 有效对照与边界

使用 Windows 创建进程时的旧式扩展点禁用策略，对**同一份未修改的交接 exe**作对照：PID 54852 首屏记录 1084.693 ms，持续151秒仍在运行，GPP64 未载入；GamePP 8个相关进程继续运行。普通启动与 GPU 对照均崩溃。

这支持“全局扩展进入宿主后的故障链”及宿主隔离的有效性，不证明 GamePP 内部缺陷的源码位置，也不证明 React/账号/所有 Tauri 版本均无缺陷。独立最小 WebView 试验因自身 manifest/随后 setup 拒绝访问而未得到有效对照，不能写成框架复现。

另外，策略继承探针中，受保护父进程策略=1、正常创建的子进程策略=0、子进程退出0。它支持本机未自动传播的结论；真实 Java 游戏及其 GamePP 功能仍需单独验收。

## 可选启动方式

```powershell
& '.\target\review-probes\overlay-20261103\final-isolated\ylmcl-desktop.exe' --host-compatibility=isolated
```

以上是本轮实际验证的候选位置。以后正常重建/发布的新 exe 同样使用该参数；当前原 release 路径仍被崩溃残余进程占用，不能把旧文件当新产物运行。

默认及 `--host-compatibility=standard` 保持原策略。isolated 在 Tauri/COM/窗口初始化之前，对本宿主调用并读回验证 `ProcessExtensionPointDisablePolicy`；失败明确报启动错误。它不修改注册表/系统防护设置、不终止 GamePP、不按 DLL 名维护黑名单，也不尝试捕获并继续执行损坏状态的进程。

**影响范围**：全局 Windows hooks、AppInit DLL、旧式 IME、Winsock LSP 等旧式扩展点。依赖这些能力的软件可能无法在启动器窗口工作；因此作为显式选项，而不是静默默认开启。现代输入法、辅助功能、账号操作、游戏运行与长时资源表现仍需实际验证，不因首屏成功就标记通过。

依据：[Microsoft 扩展点策略](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-process_mitigation_extension_point_disable_policy)、[创建进程策略与范围](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute)。WebView2 GPU 参数仅作诊断，未加入生产逻辑，遵循[官方 flags 限制](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/webview-features-flags)。

## 复验入口与证据

源码：`frontend/src-tauri/src/host_compatibility.rs`、`main.rs`。纯参数测试不修改测试宿主策略；真正策略调用由原生产物对照验证。锁定原生构建后，用独立 data/profile 目录分别启动 standard/isolated，保留 PID、产物散列、首屏、存活、模块列表和退出结果。不得关闭 GamePP 来替代共存验收。

本地原始证据在 `target/review-probes/overlay-20261103/`：两份展开栈、baseline/software-gpu/extension-policy、父子策略结果、诊断源码。转储来自本机 CrashDumps，可能包含敏感内存，不入库/不上传。调试引擎仅本地取证依赖，不进入产品依赖图。

## 最终候选结果

- 新逻辑的参数测试：2 passed / 0 failed；原生 bin Clippy `-D warnings`、fmt 与 diff 检查通过。
- release 生成了 `target/release/deps/ylmcl_desktop.exe`，Cargo 随后覆盖旧 `target/release/ylmcl-desktop.exe` 时因占用返回错误5。未关闭 GamePP、未清理旧的外部故障进程；不能将整条 cargo build 写成成功。
- 将成功链接的本次输出复制至上述 final-isolated 路径，SHA-256 `7a5733e32ccb207aec87b3afd75899d7590c99a774b65bdc8e5dd3844ee1c13f`。它直接使用新参数，不依赖诊断父进程添加策略。
- PID 57548：首屏 1013.262 ms，30秒存活，GPP64 未载入，GamePP 8个进程保持运行；正常关闭 exit0。未重新执行账号授权、输入法/辅助功能、真实游戏/在线服务器及性能全量验收。151秒的旧二进制创建时策略对照与这次最终候选结果分别记录。

裁定：提供已验证的宿主隔离兼容路径；默认普通模式的外部钩子冲突仍存在，不能宣称默认模式或所有覆盖层已兼容。GamePP 内部 IPC/初始化的具体缺陷未获私有源码证明；后续扩大默认范围前先独立复核并验证输入/辅助功能/游戏边界。

## 续查：Low 标签解释了“本程序与其他桌面应用的差异”

以下新增证据修正上一轮的边界，未修改/删除旧快照：

1. 去除全部框架与业务的 Rust Win32 窗口仍崩溃；ANSI/Unicode消息循环、提前STA或GDI+、更换exe名称均失败。随后用MSVC编译的纯C Win32窗口也复现。因此Tauri/WebView2/React/Rust运行时并非必要触发条件。
2. 纯C探针在覆盖层进入前记录实际进程完整性为 **4096（Low）**，创建同名信号量就已失败（错误5）。此前只查父PowerShell为8192（Medium），不能据此称子进程也是普通权限；这是上一轮证据缺口。
3. 工作区根目录、原生构建产物与探针都继承 `Mandatory Label / Low / NW`。Windows会因低标签的exe把新进程降到Low；换父启动器或资源管理器代理不消除文件标签，不能用它们作为等价修复。
4. 在正常用户目录创建默认安全属性文件，仅写入相同程序字节，**不修改源ACL/标签、不提权、不禁用覆盖层**。纯C探针变为Medium，GamePP信号量创建成功，GPP64已加载，8秒定时正常退出0。两份纯C探针SHA相同。
5. 完整启动器同一SHA `7a5733e3…`，**无isolated参数**在正常目录运行：PID54976、完整性8192、GPP64已加载、GamePP8进程保持运行、首屏1439.302ms、30秒存活、正常关闭exit0。这与上一轮“Low+阻止覆盖层”的存活是两种不同条件。

现可证实的链为：开发目录Low标签 → exe以Low运行 → 无法写入正常桌面覆盖层的IPC对象 → 覆盖层初始化故障及异常重入。GamePP内部空指针仍是模块缺陷，但“为何只在这些开发产物触发”的必要差异不再需要归咎于启动器业务或WebView架构。未声称所有覆盖层、所有权限环境及所有游戏功能都已通过。

依据：[Windows Mandatory Integrity Control](https://learn.microsoft.com/en-us/windows/win32/secauthz/mandatory-integrity-control)。Low与普通用户Medium不是同一个概念，IsTokenRestricted=false也不能证明完整性为Medium。

### 固化开发/验收修复

`scripts/windows-integrity.cs`只读查询文件标签和当前进程等级；`scripts/stage-native.ps1`为当前单文件原生exe提供显式验收暂存。默认输出到`%LOCALAPPDATA%\YLMCL\dev-builds\<SHA256>\ylmcl-desktop.exe`，不要求管理员。

```powershell
pwsh -File scripts/stage-native.ps1 -SourceExe '本次确切的exe路径'
```

暂存工具拒绝Low执行上下文、当前工作区内的输出目录、同样继承Low的目标和已有散列不符的文件；用CreateNew与SHA校验，不覆盖运行中或不同内容的产物。复制的是程序字节，不把开发目录安全元数据当发行资源；原工作区及其隔离设置保持不变。脚本不自动运行程序，不搬运账号、凭据、实例或世界。以后增加sidecar/DLL时，需要另扩展显式发布清单，不能沿用“只复制exe”冒称完整分发。

工具集成检查3 passed / 0 failed：幂等/源文件与标签不变、拒绝工作区目标、拒绝覆盖已变内容。Windows的repository检查包含这些用例。普通目录默认启动为首选验收方式；isolated保留为显式诊断/降级，不设默认、不再用来替代正常桌面验证。

使用暂存工具输出的正式验收路径再复验：PID46480，默认standard，无浏览器或宿主兼容参数，实际完整性8192；GPP64已加载、GamePP8进程保持运行，首屏1508.166ms，观察45秒存活后正常关闭exit0。产物SHA仍为`7a5733e32ccb207aec87b3afd75899d7590c99a774b65bdc8e5dd3844ee1c13f`。repository入口Node检查16 passed / 0 failed，Windows暂存集成检查3 passed / 0 failed。

新增原始证据：`target/review-probes/overlay-root-20261103/`，含C/Rust探针源码、各条件stderr、正常目录位置；正常目录保存完整启动结果/首屏/散列。未改系统安全设置，未关闭GamePP。账号/中文输入/辅助功能/真实游戏与长时资源仍需后续对应验收，不能由本轮窗口稳定替代。
