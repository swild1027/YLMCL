# Java管理剩余范围

状态/SHA/实际工作树与证据口径只在[CURRENT](../agents/CURRENT.md)。详细实施与原始验收过程已[归档](archive/2026-11-15-workspace/candidate/docs/JAVA-MANAGEMENT.md)；不要把记录中的旧“未验”覆盖后续实测。

## 玩家目标

没有合适 Java 时按真实需求补齐，已有环境可离线选用。桌面启动优先使用有效且兼容的实例固定路径，路径失效或版本不符时自动选用兼容的本机环境。确实缺少合适版本时可下载并继续启动。统一清单展示通过探测、可在本机运行的 Java，每条显示完整版本与路径，支持打开所在文件夹和删除。删除操作移除实际安装，确认时告知具体路径及已知的实例引用。

## 设计边界

Rust contract定义DTO；AppService统一探测、清单和生命周期。下载复用既有任务、强摘要缓存、租约与原子发布。启动沿既有LaunchPlan需求，不再复制Minecraft→Java表；安装器与游戏需求独立。首轮自动下载为Windows x64；其它平台不因代码可编译就称支持。

固定具体工件与摘要，重试不换latest；仅完整校验、解包、实际JVM探测和发布后才登记成功。目录显示真实发布时间和正式/测试类型，无来源包不虚构可选项。

删除时依据已验证的运行时身份选择操作。系统登记安装使用原卸载程序，独立运行时检查真实路径、目录边界与占用状态后处理其安装根；探测时取得的版本号不足以判定可递归删除的目录。操作完成后重新确认运行时状态并更新引用反馈。

## 安装器与组合验收要求

- J3安装器：有客户端处理器的已知 Forge/NeoForge 发布线按加载器的 Java 要求选用已探测的运行时。Windows x64 配置数据目录时支持补齐缺失版本。显式安装器 Java 优先，未知发布线可指定安装器路径。依据为 [Forge 官方支持指引](https://forums.minecraftforge.net/topic/125488-rules-and-frequently-asked-questions-faq/)、[NeoForge 安装指引](https://docs.neoforged.net/user/docs/)及 [NeoForge 26.1 发布说明](https://neoforged.net/news/26.1release/)。实际运行组合见 CURRENT。
- J5组合：Java8/16/21/25实装、实际下载中断恢复、设置切换、原版/旧Forge/现代加载器组合；游戏内进入世界与保存退出由用户手动验证。

受控HTTP/进程夹具不代替厂商JVM或游戏。按CURRENT的实际证据选择受影响验证，不按旧计划重派已完成工作。
