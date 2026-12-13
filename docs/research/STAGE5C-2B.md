# 5C-2B 外部世界历史

## 使用路径

从游戏实例库或实例「世界 → 世界历史」切到「外部来源」，本地服主从备份时间轴的「外部历史」进入同一面板。可直接选文件、完整备份目录、本地 Git 或 Restic 仓库。外部引用仅在面板内保留，关闭后重新选择，不建立第二套后台索引。发现组件文件、配置片段、索引和实际归档是四种不同的线索，均不能单独证明运行状态。自定义目录请直接选择。当前环境查找只遍历约定目录，限制深度和条目数，默认不把游戏中的普通世界当成现成备份。

选择记录并验证，检查文件列表、世界目录、世界外文件数量、版本和生产者声明。只在来源可信、停止写入、范围满足预期时使用。可在新目录 Recovered-Archive 取回完整普通文件树。Git/Restic 仅原位读取，缺失对象或错误口令不会触发远程拉取。需要长期保留的完整归档可先打开或新建独立历史库，再回到外部来源确认收录。确认前检查私人资料和服务端配置。不要把整个服务器包当成单一存档部署。

收录沿用[独立历史库和恢复步骤](STAGE5C-2A.md)。在 Restic 快照的 world/ 下按原归档层级查找世界和附带资料，查看 description 内 evidence.ArchiveV1.roots。迁出库使用独立口令。请使用 5C-2B 或更新的阅读器打开混合库，5C-2A 无法解释新证据类型。原来的玩家离线点继续可读，不改写旧点。服主原有仓库、热备、资产恢复与停服回档保持独立，外部资料只发布到新目录或独立库，不接管原服。

## 支持与证据

| 资料来源 | 本轮可用范围 | 证据与限制 |
| --- | --- | --- |
| 原版、[FTB Backups 初代](https://github.com/FTBTeam/FTB-Backups)、[Simple Backups](https://www.curseforge.com/minecraft/mc-mods/simple-backups)、[AromaBackup](https://www.curseforge.com/minecraft/mc-mods/aromabackup) | 通用完整 ZIP 或已展开目录 | 按内容验证。无法仅凭扩展名判断来源、捕获时机或是否排除区块 |
| [FTB Backups 2](https://github.com/FTBTeam/FTB-Backups-2/blob/6918152b047159411e72c3acfdf3c2ace81196e4/common/src/main/java/net/creeperhost/ftbbackups/BackupHandler.java) | ZIP、TAR.ZST、DIRECTORY | 同目录索引按文件名唯一匹配，检查 complete 和方法。文件核对长度和 SHA-1，目录不宣称与生产者摘要相同。CTI 实测 ZIP |
| [FTB Backups 3](https://github.com/FTBTeam/FTB-Backups-3/blob/63b2d52bee0714050ff518977e91ce2c0c41c413/src/main/java/dev/ftb/mods/ftbbackups/Backups.java) | JSON / JSON5，zip 与 filecopy | 匹配 success、插件与文件大小，缺少内容摘要时同名成功记录不证明同一代数据。未知插件拒收。StoneBlock 4 实测 ZIP |
| [ServerUtilities](https://github.com/GTNewHorizons/ServerUtilities/blob/2.5.4/src/main/java/serverutils/task/backup/BackupRoutine.java) | 通用容器与根目录 v1 属性 | 保留 worldId、时间和原始属性文件。可能仅备份特定区块。属性样本回归 |
| [Advanced Backups](https://github.com/HeatherComputer/AdvancedBackups/blob/01d74672e44b67ceb5e4bd0a18b861ebe0bfcaf0/core/src/main/java/computer/heather/advancedbackups/core/backups/ThreadedBackup.java) | 独立 ZIP、快照、可独立的 -full | 已知 incomplete、-partial 和链片段阻止操作。未知或重命名的片段不能可靠还原链，先用原工具重建 |
| [Textile Backup](https://github.com/Szum123321/textile_backup/tree/854511e417876197004f544e9720129a5a8efe94) | ZIP、TAR、gzip、Zstandard、bzip2、LZ4 帧 | 保留 textile_status.data，不反序列化 Java 对象。编码支持用生成样本验证，专用格式、XZ、7z、加密 ZIP 不在范围 |
| [DriveBackupV2](https://github.com/MaxMaeder/DriveBackupV2)、eBackup、ServerBackup 等 | 约定目录、组件线索和本地完整归档 | 可提取多世界和附带资料。没有远程面板、云盘或插件私有 API 接入 |
| [FastBack](https://pcal43.github.io/fastback/faq.html) / Git | 本地 Git CLI，各引用可达的最近 2000 条提交，标准本地 LFS 对象 | 按提交、树和 blob 读取，校验 blob 编号与 LFS SHA-256。无 checkout、过滤器或下载。忽略的世界文件不在提交中。需支持 --no-lazy-fetch 的 Git |
| Restic / Rustic | 本地标准口令仓库，按快照列出、读取及独立提取 | 只校验所选内容。不要与外部清理并发。官方 Restic 0.20.0 创建的仓库实测读取前后文件摘要相同 |

没有匹配索引时仅按通用容器判断。文件名线索和路径规则无法识别所有变体。未逐版本启动表中每个组件。来源可读、生产者声明、YLMCL 已持有和游戏内一致性各自独立，均不产生 save-v2 证明。环境信息保留实际 NBT 版本和可用的来源世界信息，不把当前浏览实例当作历史环境。时间轴按收录时间排列，来源时间单列。每次收录创建独立副本，单世界可由用户明确关联到原历史分支，多世界只允许整包取回。只有单世界才可恢复进玩家候选环境或长期可玩副本，世界目录之外的文件保留在历史中。

## 资源与校验

接收仅处理选中记录。普通成员按路径建立目录和 SHA-256 清单，排除 session.lock，拒绝特殊文件、链接、路径冲突、超限条目和异常世界元数据。单次最多 25 万项、64 GiB 逻辑文件、256 个世界，沿用项目可移植路径限制。ZIP 先核对成员，再复核来源和索引，经有界通道直接把解压内容送给 rustic_core，省去完整解包目录。TAR 是顺序流，收录时需要临时展开一份。目录直接入库并在发布前重新读取。接收复用草稿、仓库读回和快照发布，同库已有相同来源摘要和清单时跳过重复收录。失败可能留下未引用块，不做自动清理。

Windows release 隔离样本的文件长度合计，含独立库索引与密钥，不含验证时另建的迁出库和还原目录。空间差值以仅保留对应历史的假设计算，未删除原件。

| 样本 | ZIP 总字节 | 历史库字节 | 两者共存字节 | 仅比较两种存储 |
| --- | ---: | ---: | ---: | ---: |
| StoneBlock 4，FTB 3，7 份 | 92,122,752 | 68,552,275 | 160,675,027 | 小 25.59% |
| CTI，FTB 2，3 份 | 6,662,862,208 | 2,221,438,069 | 8,884,300,277 | 小 66.66% |

CTI 三份高度相似，第一份入库 2,200,763,385 字节，后两份分别新增约 10.8 和 9.9 MB。每份检查约 15 秒，检查加收录约 31 至 34 秒。保留全部 ZIP 时总空间增加一个库。仅浏览引用不会常驻另一份世界。独立恢复仍须预留普通文件大小。

单份 CTI 的同场景前后测试中，单任务专用的双线程池把全库校验和迁出阶段进程私有提交采样峰值从约 1168 / 1457 MiB 降到约 150 / 216 MiB，接收约 122 / 127 MiB。完整测试从 68.35 秒变为 75.47 秒。约 100 ms 采样，各一次，非工作集上限或游戏帧率结论。只限制独立历史库的校验与复制操作。

两库迁出后用官方 restic check --read-data 读遍数据。官方 restore 取回 StoneBlock 全 7 点和 CTI 首点，另用外部仓库入口取回两组末点，用独立 ZIP 读取器逐文件比对 SHA-256。未启动游戏验收这批第三方世界。外部仓库测试可通过 YLMCL_TEST_RESTIC 指定官方二进制运行 external_restic_native_repository_is_unchanged。真实归档测试 live_archives 使用 YLMCL_ARCHIVE_TEST、YLMCL_ARCHIVE_COUNT、全新 YLMCL_ARCHIVE_OUT 和独立测试用 RESTIC_PASSWORD，须预留迁出与独立提取空间。
