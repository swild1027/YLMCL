# YLMCL

YLMCL 是 Windows 上的 **Minecraft: Java Edition 启动器**，面向普通玩家、整合包玩家，以及自己开服游玩的个人和小型社区。玩家可以管理实例、下载安装并启动游戏；想和朋友开服时，可选用独立的服主套件，创建、运行、维护、备份和恢复自己的服务器。套件不默认加载，YLMCL 也不是商业多服运维平台。

桌面入口使用 Rust 与 GPUI，CLI 共用 Rust 业务服务。原 Tauri／React 桌面线路已经移除。[界面素材](frontend/README.md)由原生构建直接使用。

正式包完整解压后双击 `ylmcl-gpui.exe`，资料默认保存在当前用户的 `%LOCALAPPDATA%\YLMCL`。服主套件按需安装，两端可跨版本使用。详见[首启与版本兼容](docs/RELEASE.md)。

## 这轮内测怎么玩

完整解压 `YLMCL-…-Windows-x64.zip` 后双击 **YLMCL.exe**，保留同目录的 `runtime`。可以直接拖入整合包，也可以从游戏库找回已有游戏。首页默认回到上次确认打开游戏窗口的实例。下载另一份游戏、查看详情或者临时换一张卡片都不会替换这条记录。

需要开服时，把「开服」目录里的套件 ZIP 拖进启动器。使用 MCDR 时选择实际的 Minecraft 服务端目录。外层脚本、插件和日志仍由 MCDR 管理。想了解项目用了哪些开源工具，打开「设置 → 通知与维护 → 开源致谢」。

本轮使用手动换包。内测套件的专用签名只供配套启动器验证，Windows 程序没有发布者签名。资料默认保存在 `%LOCALAPPDATA%\YLMCL`。换包前请先备份重要存档，服主另请正常停服并在旧版中停用套件。具体操作见[随包说明](scripts/release/playtest.txt)。

## 当前已有

- **玩家端：**实例与版本管理、离线和在线账号入口、Java 发现与管理、游戏下载和整合包导入。游戏、加载器、Java 与整合包的兼容性以[验证矩阵](docs/COMPATIBILITY.md)为准，不以能启动 JVM 代替进入世界的证据。
- **资源与实例**　同一资料区可复用经校验的下载，默认独立写入。打开「设置 → 存储中心」可统计占用、预览清理当前下载缓存，或指定新实例、Java 等今后的存放位置。原有内容留在原处。整合包升级可先对比变化，再并排试装。[材料复用与回收](docs/research/STAGE5D-1.md)
- **世界与迁出**　可以复制世界、创建可长期使用的独立实例，在「游戏实例 → 世界历史」管理加密历史，或通过普通 ZIP 取回私人资料。分享整合包和公开下载引用另有各自的范围。[按用途选择](docs/research/STAGE5B.md) · [独立恢复](docs/research/STAGE5C-2A.md)
- **服主与联机**　可关联本机客户端，核对已保存的 Mod 要求，按本次运行状态直连。服主维护、备份与回档由可选套件管理。符合一致性条件的本机服可在线取点，必要时需正常停服。加密历史支持导出后用 restic 独立恢复。[双端联动](docs/research/STAGE5E.md) · [迁出与验证边界](docs/ENVIRONMENT-PORTABILITY.md)
- **Windows 原生桌面：**已有 UI 回放和真实窗口性能基线；原生资源按需创建、游戏运行时可按偏好保留或退出启动器。性能结果按版本和实验条件记录，不承诺一台机器的占用数字能推广到所有环境。[工程基线](docs/GPUI-ENGINEERING-BASELINE-2026-12-09.md)

## 设计原则与开发方向

用户始终拥有自己的游戏目录和世界。校验缓存回答「字节能否取到」，安装事务回答「什么实际发布了」，实例管理回答「哪些文件允许改」，备份回答「某个时点能否独立恢复」。四者共享证据，不共享写入权限。玩家改动不会仅因内容地址或旧记录就被自动收编。

首发功能范围、实测场景和限制见[联合验收](docs/research/STAGE5F.md)。请分别保存私人资料、必要的发行材料和历史库口令。原始来源失效时，启动器无法保证完整离线重建。

## 开发与参与

- [从干净检出构建和测试](docs/DEVELOPMENT.md) · [从一次点击追到文件写入](docs/INTERFACES.md) · [原生交互回放](docs/GPUI-UI-REPLAY.md)
- [架构与关键工程取舍](docs/ARCHITECTURE.md) · [接口](docs/INTERFACES.md) · [第二阶段收官记录](docs/research/STAGE2-CLOSEOUT.md)
- [参与开发](CONTRIBUTING.md) · [安全报告](SECURITY.md) · [首次公开前检查与第三方来源](docs/PUBLICATION.md)

## 许可与声明

YLMCL 自有代码只采用 [GPL-3.0-only](LICENSE)。第三方代码、依赖、素材和商标继续适用各自的条款；见[第三方声明](THIRD-PARTY.md)。YLMCL 是独立项目，不隶属于 Mojang 或 Microsoft，也不受其认可或支持。

YLMCL is an independent Windows launcher and a separate local-server management suite for Minecraft: Java Edition. Its native desktop and CLI share a Rust application service. See the build and validation guide above for supported workflows and their limits.
