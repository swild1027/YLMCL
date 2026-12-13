# Windows 发行与验收

YLMCL 是一个产品。玩家工作台始终随主程序交付，服主工作台按需取得独立签名的管理程序。只发布两种 ZIP，不注册其他模块。一个产品版本对应一个 GitHub Release。主程序包固定包含 ylmcl-gpui.exe 和 ylmcl-session-supervisor.exe。二者一起构建、签名、验收、切换。服主 ZIP 沿用既有套件布局、协议 1 和 Ed25519 验签。

## 信任与兼容

- 正式构建在编译时固定两个不同的 Ed25519 公钥。YLMCL_RELEASE_PUBLIC_KEY 决定发行清单，YLMCL_SUITE_PUBLIC_KEY 决定本地和在线套件。均为 32 字节原始公钥的十六进制表示。未设置公钥的源码构建不能在运行时自行取得信任。普通公告仅展示消息；即使有更新链接也不进入安装决策。
- [固定入口](https://github.com/swild1027/YLMCL/releases/latest/download/ylmcl-release.json)遵循 [GitHub 的 latest/download 约定](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases)。只接收签名 payload 中本仓库固定版本的 HTTPS Release 资产。GitHub 可能重定向到 CDN，下载器逐跳检查 HTTPS。传输方不能替换版本、平台、协议、说明、有效期、字节数和 SHA-256。清单最大 128 KiB，说明最多 2000 字符。ZIP 上限 300 MiB。
- 目标为 windows-x64。产品和两个组件各自使用单调递增的 SemVer，禁用构建元数据作为区分依据。产品版本每次递增，组件有变化才递增。复用原版 ZIP 的原 URL 与字节，不能重新压缩同一版本。不得重新签发不同内容的同版清单。清单到期前通过更高产品版本续签，可以复用两个组件。已安装版本离线可用。降级修复用更高版本重新发行。
- min_launcher 是新套件所需的最低启动器版本，min_suite 是新启动器对已装套件的最低要求。发布前实测两个下限和候选组合，协议不支持时停止。只在依赖不满足时联动，未装套件的玩家检查启动器永远不会选中套件。单独载入旧签名包仍遵循包内协议检查，旧包没有外层发行清单，不能由此推断所有新功能可用。
- 发行密钥、套件密钥、Windows 代码签名证书和 QA 密钥分别管理。生产私钥保留在离线签名机或硬件密钥设施，签名者复查提交、构建记录、版本、文件哈希和目的地。禁止把私钥、口令、未脱敏日志放进仓库、CI、命令行参数或制品。现有套件脚本读取 PEM，限隔离签名机使用，参数只给受限文件路径。登记保管人、公钥指纹、恢复副本、签名时间和轮换记录。轮换必须先验证旧入口仍能启动并信任新版本，当前引导入口固定公钥，换根需独立核验并重新分发入口。泄密时冻结分发、撤销证书、独立渠道告知并重新建立信任，不能让旧密钥独自证明新密钥。
- 假设系统时钟、初始安装、Windows 用户及其本机写权限可信。首次安装依赖清单有效期，已见最高版本保存在本机，不能抵抗同权限修改、资料回滚、断网或拒绝服务。签名证明来源，不保证签名者发布的代码无害。

## 构建与签名

1. 在干净检出核对提交和两个锁文件，执行 [开发检查](DEVELOPMENT.md)。RustSec 漏洞和不明来源阻断 CI；停止维护与撤回版本保留明确警告。正式验收必须逐条记录影响版本、依赖路径、目标、调用、替代成本和复核人。可达风险、构建输入不明、未完成分级或签名异常均暂停发行。用 cargo tree --locked -i 分别检查两个工作区，按需只更新相关依赖。
2. 用锁定工具链运行 [启动器构建](../scripts/gpui/build-windows-release.ps1) 的非 Preview 模式，服主程序用 cargo build --locked --release -p ylmcl-server-suite。关闭 ui-replay，清除 QA 环境变量。交付目录不放测试材料。主程序包不捆绑任何游戏或用户数据。版本不变的组件直接取上次验收的 ZIP 并复核哈希。
3. 新 EXE 使用受控 Windows 代码签名设施签名并取得 RFC 3161 时间戳，文件摘要和时间戳摘要均用 SHA-256。先签二进制再打包。使用 [套件打包脚本](../scripts/pack-server-suite.mjs) 和 [桥接插件](../scripts/build-permission-bridge.mjs)；主程序 ZIP 根只放上述两个 EXE。按 [SignTool 文档](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool)将 Windows SDK 的 signtool.exe 加入本次会话 PATH，在 PowerShell 7.4+ 运行以下检查，证书指纹来自独立的批准清单。留存两个 ZIP 的最终哈希。

~~~powershell
./scripts/release/verify-windows.ps1 -LauncherZip $launcher -SuiteZip $suite -LauncherCertificateSHA256 $launcherCert -SuiteCertificateSHA256 $suiteCert
~~~

4. 在仓外准备 spec.json，以下为结构示例。file 相对 spec 所在目录，替换示例日期、版本、文件、说明和链接。仓外环境的 Python 需 3.11+，可用 YLMCL_FIXTURE_PYTHON 指定。

~~~json
{
  "product":"1.2.0","expires":1900000000,"notes":"本次发行说明",
  "launcher":{"version":"1.2.0","file":"launcher.zip","url":"https://github.com/swild1027/YLMCL/releases/download/v1.2.0/launcher.zip"},
  "suite":{"version":"1.1.0","file":"suite.zip","url":"https://github.com/swild1027/YLMCL/releases/download/v1.1.0/suite.zip"},
  "min_launcher":"1.0.0","min_suite":"1.1.0"
}
~~~

5. 在已配置两个公钥的环境生成待签原文。逐字节签署 payload.json，取得原始 64 字节 Ed25519 签名。seal 重新读包复算并验签，输出文件必须不存在。只将清单和本次发生变化的 ZIP 放入同一发行草稿，不上传输入文件、私钥、QA 产物或配置。二次核对归档哈希、公开仓库路径和目标标签。正式发布、设置 latest 与发布后从公开入口复验都需要单独授权。

~~~powershell
node scripts/release/manifest.mjs prepare $spec $payload
node scripts/release/manifest.mjs seal $spec $outputDirectory/ylmcl-release.json $signature
~~~

## 隔离验收和恢复

在 Windows 开发环境中，从仓库根运行下列命令。使用独立构建目录，QA 生成两把只存在于进程内的私钥，调试构建按编译期端口将传输指向回环 HTTP，保持正式清单校验。验收使用真实工作台、监控器文件及管理程序，旧版本号和套件 UI 文件为合成样本。终端打印临时目录位置。禁止将此构建交付给用户。

~~~powershell
$env:RUSTUP_TOOLCHAIN = '1.100.0'
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP ("ylmcl-rehearsal-" + [guid]::NewGuid())
node scripts/release/qa.mjs
~~~

逐项核对主程序更新、无套件请求、首次套件安装、独立升级和复用、联动、活动租约延后、两个指针切换中断、错误签名、旧清单和改写清单。另跑真实控制台夹具及 JVM 矩阵。正式签名前须在隔离机用待交付的真实版本组合复验，并检查 Authenticode、时间戳、发布者、清单过期、干净安装和升级后旧资料。

设置 → 通知与维护提供自动和手动检查，后台下载默认关闭。确认后在下次正常启动尝试切换。原入口保留，按资料目录读取 native-desktop/releases 下的签名记录，选择完整版本目录，不在运行中覆盖 EXE。脚本和游戏恢复不触发待安装更新。活动进程和会话监控器持有共享租约。套件独立安装会检查操作租约和管理器能否退出，遇到服务器、建服或维护冲突，保留旧版本，待空闲重试。新版工作台创建成功后才提交，跨组件切换以 transition.json 和已签名的套件身份恢复。原目录和下载归档保留，不自动回收。

如果已安装制品后来损坏，优先保留资料，先从可信渠道恢复已核验的成对程序。无法确认旧入口兼容时停止切换。保留签名清单、版本目录、当前指针与脱敏错误供复核。切勿将任意 ZIP、公告链接或手改指针当成恢复依据。
