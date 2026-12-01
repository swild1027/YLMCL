# 在线备份实验：Paper 1.21.1，普通复制与 Windows VSS

**结论：不为日常增量上线 VSS 加速选项，也不开放未经协调的常规热备。** 卷影有明确的取点价值，不能简单说“没用”。下表区分关闭自动保存和玩家卡顿；两者不是一回事。

2026-12-01，Windows NTFS A:；Java 21，Paper 1.21.1-133，Xms128M/Xmx512M、SerialGC，4 个活动处理器。使用既有隔离的三维度 Paper 存档、一个回环协议玩家和测试插件；主线程定期修改已加载区块。小组为约 10.67 MiB 的源存档，大组在同一世界附加 32 个 8 MiB 的不可压缩文件模拟读盘量，并非真实 256 MiB 新探索地形。每种规模 4 次无备份基线、4 次常规、4 次真实卷影；交替两种方案次序。冷/增量指仓库首次/有父快照，不代表操作系统冷缓存。每格 2 次，不做显著性或生产负载宣称。

| 场景 | 常规关闭自动保存 | VSS 关闭自动保存 | 常规至回退点写完 | VSS 至回退点写完 |
|---|---:|---:|---:|---:|
| 小世界首次 | 0.70–1.51 s | 2.59–2.96 s | 0.70–1.51 s | 3.22–3.70 s |
| 小世界增量 | 0.56–0.60 s | 2.56–3.03 s | 0.56–0.60 s | 3.09–3.59 s |
| 附加 256 MiB 首次 | 8.69–9.41 s | 2.69–2.71 s | 8.69–9.41 s | 11.80–11.86 s |
| 附加 256 MiB 增量 | 0.79 s | 2.45–3.35 s | 0.79 s | 3.43–4.40 s |

两种方式都执行 save-off 并等到本次 save-all flush 的服务端确认。常规直接从活目录入库；VSS 在真实卷影生成后立即 save-on，再由普通权限 Rust 进程读取只读视图。表中 VSS 总耗时不含差分区查询与释放，不能当作完整清理时间。客户端不需要重连即可完成性能组。无备份的短观测窗口内没有超过 50 ms 的服务端 tick；在较大组，每轮常规和卷影都出现一个超过 50 ms 的 tick，各轮最慢 tick 分别为 105–123 ms、94–117 ms，不能据此认定玩家侧有稳定收益。用 Paper 的 ServerTickEndEvent 采样，不是渲染 FPS、网络延迟或长期 TPS。卷影仍在持有、入库结束时按卷查询的差分区用量为 30.4–31.5 MiB；非连续峰值，不能全归因于 MC。系统同时有其他负载；首次较大 JVM 内存配置因系统提交内存不足未进入测量。

**恢复反例。** 先将一个钻石放在箱子里、清空测试玩家背包并落盘；常规组在 flush 后、采集读取前，在同一 tick 里完成箱子→真实玩家背包的转移，让客户端退出以触发玩家存档。卷影组在 flush 并取得快照后做同样操作，再读快照。两份备份均恢复到独立目录，以 Paper 重开，并让同一测试身份登录。常规：箱子 1、背包 1（不可能属于同一瞬间）；卷影：箱子 1、背包 0。常规反例又独立复现一次；一次真实引擎读取失败后也观察到了 save-on 回执。这不是所有退出时序、插件数据库、进程崩溃或所有卷的完整一致性验证。协议客户端曾报告解码警告，因此只以服务端确认的登录、退出和物品计数为证。

**范围。** VSS 使用 Win32_ShadowCopy ClientAccessible、非持久安装的管理员探针；普通账号运行 JVM 与仓库，两组使用同一 capture/restore 引擎。测量中使用 10 个短期卷影（含预检、性能和恢复试验），均已请求并确认释放；未将提权组件、热备开关或绕过停服的 RPC 放入产品。1.2.8 代理 + properties 的脱敏配置样本另行通过既有只读/草稿回归，不用于模拟存档。

本机证据：<workspace>-suite-validation/hot-capture-b96f197/bench-1QIVpd/metrics.json、对应 server 和 boot-*/lab-console.log、relay.log、recheck.log、bench-VcVW8n/metrics.json。初测中的手动 pipe 中继已在复现脚本中合并为直接连接；不需要运行中继或改本机执行策略。

## 复现（仅隔离测试服）

1. 在可用空间充足的 NTFS 卷建普通用户 scratch。准备一个已经配置的 Paper 1.21.1 测试服源（paper.jar、eula.txt、libraries、cache、versions、三维度及 plugins/.paper-remapped/remap-classpath）。脚本复制资料，不接受新的 EULA，不使用生产服。
2. 用 JDK 21 的 javac -proc:none、Spigot 1.21.1 shaded API 编译 scripts/hot-backup-lab/HotProbe.java，将 class 和同目录 plugin.yml 打包为 scratch/HotProbe.jar。安装隔离客户端依赖 npm install --prefix <scratch> --ignore-scripts minecraft-protocol@1.68.0。
3. cargo test --locked -p ylmcl-server-suite --no-run --message-format=json 取得套件单测 exe。普通权限运行 node scripts/hot-backup-lab/compare.mjs <scratch> <Paper源目录> <java.exe> <单测exe>，四个路径均为绝对路径。参数 --normal 排除卷影；--normal --smoke 只做常规短测和恢复反例。
4. 仅做 VSS 实测时，在独立的管理员 PowerShell 中运行同目录 vss-probe.ps1，并传入普通权限程序打印的 -Volume 和 -RunId。若有已有卷影、空间不足、没有授权或提供程序不支持，停止 VSS 组，不把其他复制方式冒充 VSS。
