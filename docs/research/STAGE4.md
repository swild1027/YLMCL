# 第四阶段 · 信任边界与复核入口

基线 4c3449f，Windows x64，Rust 1.100.0。[发行与恢复操作](../RELEASE.md)含单仓库双制品、验收命令与密钥职责。

## 采用的做法

- 参考 [PCL CE 发行页](https://github.com/PCL-Community/PCL-CE/releases)的版本说明与资产入口、[HMCL 的下载源讨论](https://github.com/HMCL-dev/HMCL/issues/5643)和[独立配置](https://github.com/HMCL-dev/HMCL/blob/main/docs/Contributing.md)，保留国内来源与原始发行地址。对照 [Prism 的元数据生成](https://github.com/PrismLauncher/meta)和 [XMCL 的下载校验接口](https://xmcl.app/en/guide/troubleshooting)，区分版本选择、文件身份和下载路线。这里没有移植其他启动器的更新服务或信任其公钥。
- [TUF 的版本与时效原则](https://theupdateframework.github.io/specification/latest/)用于清单有效期与防回退。这里不实现 TUF 的多角色、阈值和根轮换。信任的是内置公钥和签过的字节，镜像和 GitHub 负责传输。首次引导和密钥轮换仍需要独立验收。
- [Windows 令牌信息](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-gettokeninformation)与[管道客户端 PID](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getnamedpipeclientprocessid)补充已有 ACL 和管理器映像路径核对。在既有连接上两端对比用户 SID、完整性级别和提升状态，失败即拒绝本次连接。不会创建账户、要求管理员权限或常驻新进程。

## 发现与整改

1. 原安装逻辑把浏览的候选顺序用于无摘要的根清单和 Fabric 配置，服主 Java 选择还读取浏览缓存。现由配置的原始源提供身份，有上级 SHA-1 才按偏好尝试元数据镜像。服主原版建服也核对已声明的文档摘要。Forge 侧车、历史无摘要父文档仍可直连原始源。既有材料、缓存和用户手改边界不变。
2. 下载器手工跳转和部分直接请求曾允许跨协议跳转。正式自动下载要求 HTTPS，历史已知 HTTP 地址在首次请求前升级，未知明文来源失败。显式手动保存仍支持 HTTP，任何 HTTPS 跳转不能转回 HTTP。调试构建保留回环夹具。自定义来源、旧 SHA-1、作者包内文件和第三方安装器自身的网络行为仍有各自的信任成本。
3. 本地导入、升级和资源确认补充代码执行提示，显示平台声明的内嵌依赖数量。服主导入、核心选择、扩展和维护重启就地告知，没有追加逐次确认。未静态判定程序是否安全。玩家、服主进程和游戏仍共享当前用户可访问的资源。
4. 原公告和套件入口无法完成可信在线发行。新增固定的两种交付物，独立检查与按需联动。主程序按资料目录并排切换；旧快捷方式可继续通过原入口打开。为避免替换运行中的程序，保留原入口和已下载版本。引导到更新目录时读取两个可执行文件核对摘要，成本随程序体积增长，不扫描实例。进程空闲和恢复证据只覆盖合作进程。

## 验收记录与边界

- 真实当前用户 DPAPI 往返、拒绝明文、凭据失败后索引一致性、身份调试信息和跨块日志脱敏通过。安装树、覆盖物、虚拟路径、Java 解压、事务路径越界及原件保护用现有隔离测试通过。未读取真实用户凭据或替换其数据。
- 管道同用户实连、进程路径、令牌差异断言通过。用 scripts/server-suite-smoke.mjs 在独立目录运行 JDK 17 控制台夹具，验证进程、第二管理器、运行中及维护计划阻止退出、配置冲突、备份恢复和损坏处理。未创建第二个 Windows 用户或实际切换 UAC，不把合成差异当成跨账户实机证明。
- scripts/check-launch-jvm.mjs 覆盖支持的整合包适配器和实际 JVM 自然退出。不证明进入游戏世界。GPUI 项目回放核对设置和服主套件入口。QA 发行演练使用临时双密钥、回环传输和隐藏工作台，模拟旧版本号，核对普通玩家零套件下载、按需安装、独立升级、联动、切换中断、签名失败与旧清单拒绝。未签发正式 Windows 证书或推送 Release，未签名 QA 程序未通过正式签名门禁，符合预期。
- [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html)是维护状态提示，无修补版本。锁定 chrono 0.4.45 由 GPUI 及其调度器引入，应用也用于诊断时间、公告和版本日期解析。官方清单使用整数时间及系统时钟。立即替换直接调用无法消除间接依赖，暂保留；出现适用安全公告、上游移除依赖或时间解析需求变化时重评。离线数据库另对两个工作区的 pin-project-lite、serde 系列及 GPUI 的 async-executor 报告撤回提示。发布前用新数据库核对，检查锁定源、撤回原因和实际目标，逐项决定，不对整个依赖图放行或升级。
