# 开发与验证

[存储中心、材料复用及隔离验收](research/STAGE5D-1.md) · [进程、图像、任务与世界恢复的资源对照](research/STAGE5D-2.md)

## 网络测试只准直连

YLMCL 玩家端、服主端和共用引擎的所有网络测试一律使用 **Direct**，包括手动验收、脚本、自动化回归、性能对照、获取测试索引及样本。禁用系统代理、自动代理、环境或应用代理、VPN、隧道和中转。不得尝试代理，也不得在直连失败后改用代理。只在测试进程及其子进程中明确设置直连，保持 TLS、证书和内容校验，禁止改动玩家的系统网络设置。

- 发起请求前核对测试客户端与实际路由。HTTP 客户端须显式绕过代理，例如 curl 使用 `--noproxy "*" --proxy ""`，reqwest 测试客户端使用 `.no_proxy()`。子进程不继承代理变量。仅清空环境变量不能排除系统代理或 VPN 接管。
- 直连不可用或不能确认时，记录失败目标、阶段与原因，停止对应外网测试。可继续使用已校验的本地样本或直接监听环回地址的测试源。测试源只返回本地内容，不转发公网请求。环回结果与公网结果分开报告。
- 测试镜像与官方源时，分别直连所选目标。不得借另一路径冒充原目标成功。产品网络设置仍由玩家支配。

## 干净检出：Windows x64

安装 Visual Studio C++ Build Tools（MSVC 与 Windows SDK）、Rust **1.100.0**、Node **24** 和 Python **3**。Node 与 Python 用于工程检查、夹具和回放脚本；GPUI 与根工作区的日常编译不要求 pnpm、WebView2 或安装 Tauri。首次恢复锁定依赖需要网络或已填充的本地包缓存，不需要项目作者的本机目录、账号或签名私钥。

```powershell
rustup toolchain install 1.100.0 --profile minimal --component rustfmt --component clippy
rustup override set 1.100.0
cargo build --locked --workspace
cargo build --locked --manifest-path desktop-gpui/Cargo.toml --bin ylmcl-gpui
cargo test --locked --manifest-path desktop-gpui/Cargo.toml --features ui-replay
```

可用 [Windows Release 构建脚本](../scripts/gpui/build-windows-release.ps1) 将 GPUI 主程序与最小会话监控器一同写入新的仓外目录。它不签名、不上传；`-Preview` 为隔离试用增加同目录资料标记。构建可重复执行，不等于已经证明跨机器产物逐字节相同。

Tauri 桌面线路已退役，不属于首发构建与测试基线。根测试使用 Nextest；`node scripts/prepare-test-fixtures.mjs` 会按锁定校验值取得未跟踪的上游测试包，并用 Python 3 标准库提取需要的 JSON（可用 `YLMCL_FIXTURE_PYTHON` 指定解释器）。不运行下载的 JAR。真实 JVM 矩阵还需外部 JDK；签名套件的真窗验收另有独立入口。

## 封闭内测包

在已准备锁定依赖、Windows SDK、JDK 21 和两份已知 API 的干净开发分支执行。打包器用已核验的本地输入，编译和校验全程可离线完成。输出目录应当尚不存在。普通开发仍可直接使用 Cargo。

```powershell
$env:RUSTUP_TOOLCHAIN = '1.100.0'
node scripts/release/closed-beta.mjs $newOutput $jdk21 $spigotShaded $luckPermsApi
```

[打包入口](../scripts/release/closed-beta.mjs)在内存中生成本批次套件专用密钥，只把公钥交给启动器。重建会产生新的配对。玩家只需「玩家版」中的 YLMCL.exe。服主使用「服主版」中的同一个 EXE 和配套 ZIP，拖入后核对并载入。保留自己这一批的 `build.json` 和校验值以便核对。更换内测套件前，先使用原版停止服务并停用旧套件。不要混用不同批次的组件。

[配套文件检查](../scripts/release/beta_bundle.py)核对两份 EXE 内容相同，监控组件仅内置一份，签名套件单独提供。使用说明与许可随 EXE 内置。需要移交运行中游戏时，在资料区 native-desktop/runtime 按摘要创建或复用监控程序，在交接前重新核对文件并保持打开。已有不匹配的文件不会被覆盖或运行。常规在线发行和开发回放各自保持原有入口。只复核内测实际依赖时，使用 `node scripts/check-architecture.mjs --product`。

仅修复同批次的客户端时，可以使用自己保留的可信构建回执和对应的服主版目录（旧批次传原包解压目录）。先核对 SHA-256。以下命令只重建启动器，HF 序号留在构建记录中。原运行组件和套件必须逐字节相同，套件仍用原公钥验签。不要使用玩家提供的回执作为信任来源。会话、服主套件或通信协议有变动时另建批次。

```powershell
node scripts/release/closed-beta.mjs $newOutput --client-fix $trustedBuildJson $previousFolder
```

## 选择检查

`node scripts/check.mjs --scope <范围> --plan` 输出真实目录和命令；删除 `--plan` 执行。[CI 工作流](../.github/workflows/check.yml)是自动门禁的权威来源。`--scope all` 是本机组合，不代替真窗或实物验收。检查锁定依赖以及实际修改的入口；涉及 wire 时见[接口索引](INTERFACES.md)。

| 范围 | 用途 |
| --- | --- |
| `repository` / `architecture` | 文档和 Git；Cargo 边界和共享层的诊断输出 |
| `rust` / `rust --package <包名>` | 根 Rust；可缩小到一个包 |
| `launch` | 启动计划与真实测试 JVM |

### Rust 测试与诊断

本地按 [CI](../.github/workflows/check.yml)安装 Nextest；并发和时限由 [.config/nextest.toml](../.config/nextest.toml)配置。用例共享资源造成不稳定时，先隔离资源，不用重试掩盖。

### Rust 依赖审计

[deny.toml](../deny.toml)定义依赖策略，CI 阻断不明来源与漏洞，停止维护保留为警告。见[发行验收与密钥管理](RELEASE.md)和[第四阶段边界记录](research/STAGE4.md)。发布许可仍需仓库所有者判断。

## 命令失败排查

先区分工具未能执行、命令未命中和业务断言失败。

内测前的跨模块修正、可重复的测试和测量边界见[首轮封闭内测复核](research/CLOSED-BETA1-CHECKS.md)。

## 本机 MCDR

可单独运行 `python -I scripts/server-mcdr-smoke.py <套件程序绝对路径> <JDK目录> <临时目录>`。使用已装 MCDReforged 的独立 Python。Windows 上已用 2.16.3、Python 3.12 和 JDK 17 验证。脚本只在新目录生成离线 Java 控制台，并关闭 MCDR 的更新检查与遥测。运行时会打开本次测试的 MCDR 控制台，桌面自动化应放入隔离桌面。用 `node scripts/server-world-lock-smoke.mjs <套件程序> <临时目录> <JDK目录>` 验证真实 Java 文件锁、失败不发布、历史不变及停服后恢复。

从当前用户检查过的服务端目录向上识别一层。配对仅支持 Windows 本机、普通的直接子目录和外层 `plugins` 目录。插件由已签名套件内置，写入前检查目录身份与确认结果，拒绝覆盖同名文件。配对凭据由 Windows 当前用户保护。复制 MCDR 目录、移动工作区或更换套件时，应先解除配对并在新位置重新确认。撤销时只删除可确认原样的插件。游戏服备份不包含外层管理文件。

连接借用已有本机命名管道，拒绝网络连接，校验对端 Windows 身份、进程及配对。插件以当前控制台权限提交 MCDR 指令。连接不会隔离不可信 Python 或同账号插件，用户必须信任所选环境。外部已运行的 MCDR 由原操作者管理。受托打开使用明确选择的 `python.exe -I -X utf8 -m mcdreforged start --no-server-start`，确认游戏启动时再核对目录、配置与运行代次。插件本身仍可执行其自有逻辑。失联时不宣称停服，不重发可能已经执行的命令，不回退到直接启动 Java。配对期间不执行需要绕过 MCDR 启动的自动维护。

上游依据包括 [MCDR 目录和命令](https://docs.mcdreforged.com/en/latest/configuration.html)、[ServerInterface](https://docs.mcdreforged.com/en/latest/code_references/ServerInterface.html) 和 [MCDR CLI](https://docs.mcdreforged.com/en/latest/cli/index.html)。入口以工作目录为准，管理器进程存活不能替代游戏就绪事件。接入外部已运行的服务器只读取连接后的有界输出。

## 安装与运行

原生 Windows 基线使用 MSVC Rust 工具链、C++ Build Tools 与 Windows SDK。需要私服、分发密钥或真的游戏时单独准备隔离验收资料。

## Windows 原生验收

源工作区在 Low 完整性标签下时，[暂存工具](../scripts/stage-native.ps1)能准备同名、同字节的单文件对照副本。游戏交接与内测验收使用完整解压后的目录。见[原生验收分层](UI-VERIFICATION.md)。

## 构建服主套件的权限查询插件

[构建入口](../scripts/build-permission-bridge.mjs)需要 JDK 21、Spigot shaded API 和 LuckPerms API；脚本核对编译输入的 SHA-256。运行依赖由 Paper 和 LuckPerms 提供。套件通过[签名打包入口](../scripts/pack-server-suite.mjs)生成，验收宿主应信任对应公钥，不使用发布私钥。

## 双端真窗回归

[本地发行演练](../scripts/release/qa.mjs)覆盖签名套件分发与更新。[拖入回放](../scripts/gpui/drop-intake-replay.mjs)接受独立测试目录和本地签名套件。两者均不代表实际入服。

## 工作树维护

`node scripts/brief.mjs` 输出树、分支、脏文件和交接位置；需要正文时传 `--handoff`。[工作区整理和 GitHub 源码](WORKSPACE.md)列出预览／清理命令、工具存放位置和独立源码导出方法。

## 启动兼容回归

直连、试跑和恢复的定向验证见[5F 交叉复核](research/STAGE5F-CROSS.md)。签名双端使用独立资料和测试密钥。带 jlink 的 JDK 17 还可在试跑夹具中构建最小随包 Java，核对源运行时离线后的真实启动。

设置 `YLMCL_COMPAT_JDK` 为本机 JDK 17，再运行 `node scripts/check.mjs --scope launch`。[测试矩阵](../crates/ylmcl-app/tests/support/pack_launch_matrix.rs)对十种格式分别运行默认位置有图、无图和含中文与空格的独立存储位置有图三组。夹具使用真实 JVM，不代表进了 Minecraft 世界。启动参数与文件身份的差异见[联合验收](research/STAGE5F.md)。

真实旧包或加载器回归用同一公开入口和测试副本：

~~~powershell
& $builtCli versions add --data-dir $qaData --path $copiedGameRoot --json
& $builtCli instance launch --data-dir $qaData --id $testInstanceId --wait --timeout 900000 --json
~~~

记录客户端、加载器、Java、实际达到的阶段和退出码。先确认测试副本具备合法共享资源和库；不要把缺件、超时或渲染初始化误判为真实实例兼容结论。
