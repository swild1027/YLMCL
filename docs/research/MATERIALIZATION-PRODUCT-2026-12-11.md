# 独立物化与显式共享的产品边界

后续变更见 [6Z5 存储与版本隔离](STAGE6-6Z5.md#存储和版本隔离)。下文仅支持模组的范围属于早期实现，现已扩展到经校验且能独立恢复的游戏文件和资源。

纠偏基线：`2b89cfb9`（与原纠偏工作树 Git 树一致）。延续[数据主权](../DATA-SOVEREIGNTY.md)：可重新获取的发行材料不承担永久离线恢复义务，玩家资产仍可独立迁出。

## 一条安装写入契约，两种独立物化，一种额外授权

- [InstallTransaction::stage_path](../../crates/ylmcl-storage/src/install.rs) 根据实际文件系统、同卷及文件身份，在普通独立复制和 ReFS 块克隆之间选取。两者都发布不同文件对象，后续写入独立，校验与刷盘后才提交。未有足够证据、跨卷或原生失败仍可复制。ReFS 不要求设置、不改实例隔离。
- NTFS 的两个实例则由玩家明确选择，共用受保护的一个部署对象。部署对象不是 CAS 或可信原包，修复从各实例自己的收据找独立材料。退出不会取消 Mod 归属、附加集合、版本隔离或现有安装。
- [实例预估与部署](../../crates/ylmcl-app/src/managed_sharing.rs) 共用发行收据交集、附加层归属和退出意图。预估不下载、不登记；提交仍依据实际对象与摘要，不信任前端结果。CAS、DAG 和声明式协调继续保留原有职责，没有另建安装器、缓存或全局调度服务。

## 玩家入口

在「管理实例 → 版本资料与修复 → 存储共享」打开。可看该实例的共享文件、关联实例、全池实测文件分配差，以及退出需写回的数据量和当前卷可用量；这些是不同口径。选择另一实例后先估算，再明确启用。支持单文件保留现状并转独立、从发行来源单侧修复、停止全局新增、回收未使用对象。退出以原事务分批办理，可在一批结束后暂停，重新打开会延续后端的退出状态。默认不启用，普通窗口不会预读共享数据；迁出沿用现有「导出 → 迁出玩家资料」。

## ReFS 真卷与实包对照

实验只在公开仓库标准 Windows 2025 runner 的新建 VHDX 内执行，镜像映射校验拒绝已有磁盘和系统盘。真实文件系统为 ReFS、4 KiB 簇。[既有 P1 两个用例](https://github.com/swild1027/YLMCL/actions/runs/48719383821)确认 `RefsBlockClone`、实际独立写入以及跨卷复制回退；[优化构建实包对照](https://github.com/swild1027/YLMCL/actions/runs/48721058953)再次在实际事务入口确认跨卷 `IndependentCopy`。使用[官方 GTNH](https://www.gtnewhorizons.com/version-history/)的固定档案摘要，只取顶层 Mod JAR。

| 工作负载 | 块克隆实际命中 | 正文写入计数：复制 → 自动克隆 | 暂存墙钟：复制 → 自动克隆 |
| --- | --- | --- | --- |
| 2.9.2 同版，243 个 JAR | 74，499,671,418 B（约 91.4% 的字节） | 546,645,302 → 46,973,884 B | 5.13–6.72 s → 2.89–3.81 s |
| 2.9.0 与 2.9.2 共同的 158 个 JAR | 33，113,632,775 B（约 78.3%） | 145,033,783 → 31,401,008 B | 0.99–1.42 s → 0.99–1.91 s |

每组两次/模式交错；写入是 **进程 I/O 计数，不是设备物理写入**。读入仍为各组全部正文，提交耗时大致重叠，不能把省下的写入比例当作提速。跨版本两对照的 VHD 可用空间变化约 183 MB（复制）/ 51 MB（克隆），是特定卷的取样；同版的 ReFS 整卷可用空间被后台分配/回收扰动，甚至出现负增量，不用它报精确物理节省。最大样本约 65.3 MiB，克隆约 3.0 ms、双摘要约 237.5 ms、刷盘约 0.5 ms；分步观察不等同于所有文件总时间。

当前 1 MiB 阈值已经覆盖多数实际字节，保留；不因克隆返回成功而省略正文核验，不扩建长期文件系统矩阵。实验脚本留在 `codex/refs-validation`，不进入正常 CI。

## 未扩大范围

NTFS 只纳入有发行证据且没有被玩家选择或附加层接管的顶层 JAR。真实同版先前已通过，跨发行使用同一判定，不能由摘要相同推断写入权限。有实际误写或补丁需求的文件可以独立化；普通 ACL 不是同账户恶意进程沙箱。不增加资源类别、常驻状态监控或默认共享，不涉及 WOF、WIM、wimlib 或 VFS。整包工况、峰值内存、设备 I/O 及不同驱动版本未由上述物化测试统一度量。

## 6Y · 三种写入方式复查

同一个启动入口下，普通文件与 ReFS 块克隆都是独立可写的文件。NTFS 硬链接是玩家明确选择的另一种关系。目录隔离、安装来源、内容校验与存储方式分别判断。保持 [Microsoft 对硬链接的定义](https://learn.microsoft.com/en-us/windows/win32/fileio/hard-links-and-junctions)及 [ReFS 块克隆约束](https://learn.microsoft.com/en-us/windows-server/storage/refs/block-cloning)。

| 路径 | 实际接线与证据 | 保留条件 |
| --- | --- | --- |
| 独立文件 | 发行版安装的 [stage_from_cache](../../crates/ylmcl-orchestrator/src/lib.rs)、[附加内容](../../crates/ylmcl-app/src/addons.rs)、[世界迁出](../../crates/ylmcl-app/src/player/world_management/transfer.rs)进入 [stage_path](../../crates/ylmcl-storage/src/install.rs)。本机两个 NTFS 卷同卷与跨卷实测 `IndependentCopy`，4 MiB 目标可单改，替换失败回滚后保留旧目标和原始来源。 | 外部写入、解压流等按各自路径处理。没有把所有本地文件宣称为经过同一个克隆入口。 |
| ReFS | [materialize](../../crates/ylmcl-storage/src/materialize.rs)及 [共享下载缓存](../../crates/ylmcl-download/src/cache.rs)按打开的源句柄检查 ReFS 与块引用能力。至少 1 MiB，独立目标、同卷，克隆后复验身份、链接数、摘要及刷盘。当前无 ReFS 卷。本轮复核了 [真实事务日志](https://github.com/swild1027/YLMCL/actions/runs/49068341367/job/150935837013)中首次发布与替换回滚均命中克隆，以及 [跨卷实包日志](https://github.com/swild1027/YLMCL/actions/runs/48721058953/job/149767325342)的独立复制。 | 对比 `31ee475`，原生克隆与核验主体、reflink-copy 0.1.33 未换。新增的缓存入口没有当作本轮真卷实跑。卷支持不等于单文件命中。克隆不可用可独立复制，校验失败必须报错。 |
| 显式 NTFS 共享 | [原生入口](../../desktop-gpui/src/player/manage/maintenance/sharing.rs)→ [应用服务](../../crates/ylmcl-app/src/managed_sharing.rs)→ [文件身份、写保护与部署](../../crates/ylmcl-storage/src/deployment.rs)。两次真实 Shell 投递导入两个同名包，2 MiB 模拟 Mod 的链接数从各 1 变为同一文件的 3，含一个受保护对象。原地写入被拒绝。第二份退出后为 2 和 1，改写退出的游戏不影响对方。 | 仅资料区内、同一 NTFS 卷、受管独立游戏且有发行证据的顶层 Mod。外部接入与迁到资料区以外的位置不强行纳入。附加层、玩家保留、退出项及未知别名不代替授权。 |

### 已修复的失败路径

在旧版「共享」预览后改变一份 Mod，长度不变。文件仍独立，原窗口却提示共享已更新，开启了全局新增并留下两份登记。现在预览绑定到双方 ID、实际目录、名称、文件对象、发行摘要和共享开关。确认只处理已预览的目标，在共享租约和游戏写入保护内重验。首批校验失败没有游戏标记、登记或全局启用。真实用户的脚本仍可分别设置全局策略和部署。

部署按原有 16 项分批记账，不对已经完成的批次作整包回滚承诺。测试中第 20 个文件改变，前 16 个仍能在重开后核对，全局新增保持关闭，后四个没有发布。恢复被修改的样本后重新确认，只处理剩余四项。另查了来源相同但物理文件更换、其他窗口停用、单侧替换和修复、丢失记录时拒绝修改与独立迁出。

[端到端回放](../../scripts/gpui/storage-paths-replay.mjs)使用带 ui-replay 的调试构建和新输出目录。[共享集成测试](../../crates/ylmcl-app/tests/sharing_integration.rs)直接检查物理身份、内容和账本。跨卷测试显式提供两个不同卷上可写的临时父目录 `YLMCL_COPY_TEST_FROM`、`YLMCL_COPY_TEST_TO`，运行 `cargo test -p ylmcl-storage --lib cross_volume_copy -- --ignored --nocapture`。真 ReFS 测试只接受实际块克隆。
