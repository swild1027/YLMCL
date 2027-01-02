# Windows 发行与验收

YLMCL 是一个产品。玩家工作台始终随主程序交付，服主工作台按需取得独立签名的管理程序。从 1.0.2 起，玩家下载 YLMCL.zip，解压后只有 YLMCL.exe。会话监控器嵌在程序内部，游戏交接时按摘要释放到资料目录并验证。自动更新仍为 1.0.1 保留包含 ylmcl-gpui.exe 和 ylmcl-session-supervisor.exe 的协议包，沿用完整签名和原子切换。玩家入口与协议包中的主程序必须逐字节一致。服主 ZIP 使用原生文件布局、协议 1 和 Ed25519 验签。

## 1.0.1 公开测试版

本批 Windows x64 可执行文件经发行者确认按公开测试版交付，未做 Authenticode 签名。更新验签启用。首装和从关闭更新的内测版升级都需手动解压主程序 ZIP，保留两个 EXE。更新器读取本仓库 latest/download 的签名清单，所以在 GitHub 将公开测试批次标为 Latest，标题和说明注明公开测试。该渠道与可选公告源独立。启动器版本 1.0.1，服主组件继续使用原有 0.3.0-beta.1 签名包。后续发版需保留发行与套件的公钥，先通过 manifest.mjs prepare 生成签名请求，再由签名环境生成签名，使用 seal 重建并验证清单。不要用新密钥替换旧版已经信任的公钥。

下载失败卡片和设置的启动器更新面板都提供「一键反馈」和「诊断与反馈」。点击一键反馈仅发送任务种类、错误码、原因、站点代号和失败项数量五个数字，不发送详情。服务按 15 分钟合并同组，每个时段最多接受 100 组。GitHub 主分支的 feedback-summary.yml 每小时读取近 7 天前 40 组并更新同一条 Issue。匿名统计不代表人数。只在收到成功回执时提示已收到。

切换接收服务时，可在有 HTTPS 反向代理的服务器使用 Node 24+ 运行 `node scripts/feedback-receiver.mjs /var/lib/ylmcl/feedback.db`，将 /v1 和 /summary 转发至本机 8787，限制请求频率并关闭本接口的访问日志。更新 GitHub Actions 仓库变量 YLMCL_FEEDBACK_URL 为服务基址。验证后在新版签名清单的 feedback 字段提供完整 HTTPS 地址（含 /v1），沿用原版程序摘要及其 URL，单调提高产品版本。旧入口按原地址继续服务未更新配置的玩家。生产网络不可达时，玩家仍可走 GitHub 手工反馈。

桌面进程保留最近 128 条共享命令错误和主机诊断事件，只存在内存中，包含可能已恢复的中间错误。失败任务另外读取该次执行已有的阶段和文件记录。导出采用 TXT 新建，现有文件不会被覆盖。日志经过常见凭据过滤，仍可能包含路径和个人信息。公开摘要按固定字段单独生成，仅在玩家点击后打开 GitHub 新建 Issue 页面，需在浏览器确认提交。摘要不携带原始日志、文件路径、账号、剪贴板或用户自定义下载地址。开源构建默认没有发行密钥，不会自行信任网络下发的密钥。

## 小范围内测

[本地内测构建](DEVELOPMENT.md#封闭内测包)按一份玩家 ZIP 交付。解压后只有一个主入口 `YLMCL.exe`。游戏监控程序放在 `runtime` 下，服主套件保留为「开服」下可选择载入的独立签名 ZIP。沿用用户资料目录，不放试用标记或演示资料。内测不使用在线更新，也不作 Windows 代码签名。下文描述常规在线发行的独立制品与信任设置。

## 首次使用

解压 YLMCL.zip 后双击 YLMCL.exe。脚本 scripts/release/player_zip.py 会核验内嵌组件和摘要，拒绝将普通双文件构建单独改名发给玩家。正式包默认使用当前用户的 `%LOCALAPPDATA%\YLMCL`，更换解压目录仍使用同一份资料。显式指定 `--data-dir` 时优先采用该目录。带试用标记的包继续使用旁边的 preview-data，标记损坏时停止，避免误开正式资料。脚本、会话恢复及单独的服主快捷方式仍需显式资料目录。

## 更新后无法打开工作台

如果更新后启动器仍在加载，请先给它完成启动的时间。新候选超过 60 秒未确认时，原入口停止等待并留下状态，不结束候选进程，也不宣布更新成功。迟到的工作台仍可按原协议完成确认。

若新版反复无法打开，先正常退出启动器和游戏，确认没有工作台、游戏监督或更新操作占用资料区。保留正在运行的服务器。用支持此选项的原解压目录打开 PowerShell，运行 `./ylmcl-gpui.exe --recover-launcher`。平时显式指定资料区时，继续在其后加 `--data-dir "原资料绝对路径"`。试用包保持原隔离规则。

此选项只从原入口打开一次玩家工作台，沿用当前套件兼容性检查。不能指定其他 EXE，不能与启动脚本、恢复会话或直接打开服主模式合用。存在未结算的切换时先核对事务，资料忙时拒绝。不会撤销有效激活记录或清空候选，下次正常启动仍遵循签名版本。不要手改发行记录。长期修复仍需更高版本的正式发布。

开发验收用 `node scripts/release/qa.mjs --recovery-only`。隔离 QA 入口覆盖待激活与已激活场景、慢启动、超时持租约和延迟确认。

## 信任与兼容

- 正式构建在编译时固定两个不同的 Ed25519 公钥。YLMCL_RELEASE_PUBLIC_KEY 决定发行清单，YLMCL_SUITE_PUBLIC_KEY 决定本地和在线套件。均为 32 字节原始公钥的十六进制表示。未设置公钥的源码构建不能在运行时自行取得信任。普通公告仅展示消息；即使有更新链接也不进入安装决策。
- [固定入口](https://github.com/swild1027/YLMCL/releases/latest/download/ylmcl-release.json)遵循 [GitHub 的 latest/download 约定](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases)。只接收签名 payload 中本仓库固定版本的 HTTPS Release 资产。GitHub 可能重定向到 CDN，下载器逐跳检查 HTTPS。传输方不能替换版本、平台、协议、说明、有效期、字节数和 SHA-256。清单最大 128 KiB，说明最多 2000 字符。ZIP 上限 300 MiB。
- 目标为 windows-x64。产品和两个组件各自使用单调递增的 SemVer，禁用构建元数据作为区分依据。产品版本每次递增，组件有变化才递增。复用原版 ZIP 的原 URL 与字节，不能重新压缩同一版本。不得重新签发不同内容的同版清单。清单到期前通过更高产品版本续签，可以复用两个组件。已安装版本离线可用。降级修复用更高版本重新发行。
- 默认跨版本兼容。min_launcher 是套件所需的最低启动器版本，min_suite 是启动器对已装套件的最低要求。两端版本号独立，只有协议、数据语义或必要安全要求确实不兼容时才提高下限，并记录具体原因。普通功能、视觉或性能迭代沿用原要求。局部能力优先向后兼容，缺失时仅停用该功能。只在依赖不满足时联动，未装套件的玩家检查启动器不会选中套件。
- 启动器编译时用 YLMCL_LAUNCHER_MIN_SUITE 指定最低套件版本，未设置时为 0.0.0。运行时从自身 EXE 读取；手动解压、首次使用、更新和回退遵守同一要求。旧激活记录及最近检查到的发行信息不改变本机程序的要求。新候选启动时还会核对自身与签名清单是否一致。
- 构建使用 [Rust 的 link_section](https://doc.rust-lang.org/reference/abi.html#the-link_section-attribute) 将同一份版本值放在只读 .ylmcl 区段。prepare 和 seal 按 [Windows PE 区段表](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#section-table-section-headers)从最终 ZIP 中的启动器读取该值。区段缺失、重复、格式异常或与 min_suite 不一致时停止签发。旧的无区段 EXE 不能直接用作新发行资产，需重新构建并递增启动器组件版本。
- 套件打包时将 YLMCL_SUITE_MIN_LAUNCHER 写入套件签名清单。协议 1 初始无额外版本限制，默认 0.0.0，已有更高门槛的版本必须显式保留。签名前及封装时按 SemVer 核对候选组件均满足下限，并核对内外 min_launcher 一致。版本号不得代替套件身份。
- 当前套件由 current 指向的已签名 release.json 的 SHA-256 确定。新版在线及本地安装读取包内要求。历史本地签名包没有下限时沿用协议 1。在线安装这种旧包时，在该身份的目录保存签名发行原文 origin.json，通过已验签的 ZIP 摘要及包内清单摘要核对归属，需要保留相应归档。没有发行凭据的历史安装无法追溯额外的发行版要求。
- 发行密钥、套件密钥、Windows 代码签名证书和 QA 密钥分别管理。生产私钥保留在离线签名机或硬件密钥设施，签名者复查提交、构建记录、版本、文件哈希和目的地。禁止把私钥、口令、未脱敏日志放进仓库、CI、命令行参数或制品。现有套件脚本读取 PEM，限隔离签名机使用，参数只给受限文件路径。登记保管人、公钥指纹、恢复副本、签名时间和轮换记录。轮换必须先验证旧入口仍能启动并信任新版本，当前引导入口固定公钥，换根需独立核验并重新分发入口。泄密时冻结分发、撤销证书、独立渠道告知并重新建立信任，不能让旧密钥独自证明新密钥。
- 假设系统时钟、初始安装、Windows 用户及其本机写权限可信。首次安装依赖清单有效期，已见最高版本保存在本机，不能抵抗同权限修改、资料回滚、断网或拒绝服务。签名证明来源，不保证签名者发布的代码无害。

## 构建与签名

1. 在干净检出核对提交和两个锁文件，执行 [开发检查](DEVELOPMENT.md)。RustSec 漏洞和不明来源阻断 CI；停止维护与撤回版本保留明确警告。正式验收必须逐条记录影响版本、依赖路径、目标、调用、替代成本和复核人。可达风险、构建输入不明、未完成分级或签名异常均暂停发行。用 cargo tree --locked -i 分别检查两个工作区，按需只更新相关依赖。
2. 用锁定工具链运行 [启动器构建](../scripts/gpui/build-windows-release.ps1) 的非 Preview 模式，服主程序用 cargo build --locked --release -p ylmcl-server-suite。关闭 ui-replay，清除 QA 环境变量。交付目录不放测试材料。主程序包不捆绑任何游戏或用户数据。版本不变的组件直接取上次验收的 ZIP 并复核哈希。
新套件包含管理器、权限桥、发行清单及签名。打包不依赖网页工具链。安装器对带有网页资源的验收包仍检查完整文件集和摘要，不执行其中的网页代码。

3. 新 EXE 使用受控 Windows 代码签名设施签名并取得 RFC 3161 时间戳，文件摘要和时间戳摘要均用 SHA-256。先签二进制再打包。使用 [套件打包脚本](../scripts/pack-server-suite.mjs) 和 [桥接插件](../scripts/build-permission-bridge.mjs)；自动更新协议 ZIP 根只放上述两个 EXE。玩家包必须只包含 YLMCL.exe。按 [SignTool 文档](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool)将 Windows SDK 的 signtool.exe 加入本次会话 PATH，在 PowerShell 7.4+ 运行以下检查，证书指纹来自独立的批准清单。留存两个 ZIP 的最终哈希。

~~~powershell
./scripts/release/verify-windows.ps1 -LauncherZip $launcher -SuiteZip $suite -LauncherCertificateSHA256 $launcherCert -SuiteCertificateSHA256 $suiteCert
~~~

4. 在仓外准备 spec.json，以下为结构示例。file 相对 spec 所在目录，替换示例日期、版本、文件、说明和链接。仓外环境的 Python 需 3.11+，可用 YLMCL_FIXTURE_PYTHON 指定。

~~~json
{
  "product":"1.2.0","expires":1900000000,"notes":"本次发行说明",
  "launcher":{"version":"1.2.0","file":"launcher.zip","url":"https://github.com/swild1027/YLMCL/releases/download/v1.2.0/launcher.zip"},
  "suite":{"version":"1.1.0","file":"suite.zip","url":"https://github.com/swild1027/YLMCL/releases/download/v1.1.0/suite.zip"},
  "min_launcher":"0.0.0","min_suite":"0.0.0"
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

只复核启动器内置要求时运行 `node scripts/release/qa.mjs --floor-only`。测试使用临时签名和独立资料，构建零下限和非零下限两份 QA 程序，解压后以实际管理请求验证无记录、旧记录与兼容对照，并核对签发前拒绝错误下限。

只复核套件回退时设置 YLMCL_COMPAT_JDK 为 JDK 17，运行 `node scripts/release/qa.mjs --fallback-only`，签名前比较用 `node --test scripts/release/versions.test.mjs`。核对独立和协调安装、同版不同身份、历史包及运行中服务器拒绝切换。启动器制品不可用时按当前套件自身要求判断。无法确认兼容或事务归属时，保留玩家入口，暂停服主管理，不停服、不删除套件登记或用户资料。

如果已安装制品后来损坏，优先保留资料，先从可信渠道恢复已核验的成对程序。无法确认旧入口兼容时停止切换。保留签名清单、版本目录、当前指针与脱敏错误供复核。切勿将任意 ZIP、公告链接或手改指针当成恢复依据。
