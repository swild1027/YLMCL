# YLMCL

YLMCL 是 Windows 上的 **Minecraft: Java Edition 启动器**，面向普通玩家、整合包玩家，以及自己开服游玩的个人和小型社区。玩家可以管理实例、下载安装并启动游戏；想和朋友开服时，可选用独立的服主套件，创建、运行、维护、备份和恢复自己的服务器。套件不默认加载，YLMCL 也不是商业多服运维平台。

桌面入口使用 Rust 与 GPUI，CLI 共用 Rust 业务服务。原 Tauri／React 桌面线路已经退役，不是构建、发布或兼容性验收基线；部分素材和历史源码仍保留在树中。

正式包完整解压后双击 `ylmcl-gpui.exe`，资料默认保存在当前用户的 `%LOCALAPPDATA%\YLMCL`。服主套件按需安装，两端可跨版本使用。详见[首启与版本兼容](docs/RELEASE.md)。

## 当前已有

- **玩家端：**实例与版本管理、离线和在线账号入口、Java 发现与管理、游戏下载和整合包导入。游戏、加载器、Java 与整合包的兼容性以[验证矩阵](docs/COMPATIBILITY.md)为准，不以能启动 JVM 代替进入世界的证据。
- **资源与实例：**同一资料范围的实例可以复用经校验的下载，安装结果保持独立可写。缓存丢失不会删除已安装文件。CLI 能盘点和预览共享缓存清理、检查实例修复材料；这些控制尚未接入桌面界面。[存储与回收的边界](docs/research/CAS-MAINTENANCE-2026-12-09.md)
- **服主与数据迁出：**套件可在满足捕获条件的本机服务器上取得世界回退点，使用 rustic_core 去重保存；支持恢复到新目录和导出可由 restic 独立读取的加密历史。玩家迁出使用普通 ZIP，保留受支持的原生目录，不封装成只有 YLMCL 能读的格式。[迁出与验证边界](docs/ENVIRONMENT-PORTABILITY.md)
- **Windows 原生桌面：**已有 UI 回放和真实窗口性能基线；原生资源按需创建、游戏运行时可按偏好保留或退出启动器。性能结果按版本和实验条件记录，不承诺一台机器的占用数字能推广到所有环境。[工程基线](docs/GPUI-ENGINEERING-BASELINE-2026-12-09.md)

## 设计原则与开发方向

用户始终拥有自己的游戏目录和世界。校验缓存回答「字节能否取到」，安装事务回答「什么实际发布了」，实例管理回答「哪些文件允许改」，备份回答「某个时点能否独立恢复」。四者共享证据，不共享写入权限。玩家改动不会仅因内容地址或旧记录就被自动收编。

后续重点是让真实整合包更新更准确地区分玩家修改、上游变化和磁盘观测，并扩大已验证的增量执行。完整的离线重建、全场景自动协调等不属于现有能力。

## 开发与参与

- [从干净检出构建和测试](docs/DEVELOPMENT.md)
- [架构与关键工程取舍](docs/ARCHITECTURE.md) · [接口](docs/INTERFACES.md) · [第二阶段收官记录](docs/research/STAGE2-CLOSEOUT.md)
- [参与开发](CONTRIBUTING.md) · [安全报告](SECURITY.md) · [首次公开前检查与第三方来源](docs/PUBLICATION.md)

## 许可与声明

YLMCL 自有代码只采用 [GPL-3.0-only](LICENSE)。第三方代码、依赖、素材和商标继续适用各自的条款；见[第三方声明](THIRD-PARTY.md)。YLMCL 是独立项目，不隶属于 Mojang 或 Microsoft，也不受其认可或支持。

YLMCL is an independent Windows launcher and a separate local-server management suite for Minecraft: Java Edition. Its native desktop and CLI share a Rust application service. See the build and validation guide above for supported workflows and their limits.
