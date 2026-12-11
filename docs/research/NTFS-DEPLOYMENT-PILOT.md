# NTFS 显式共享试点

默认不共享。这个入口是适合限量验收的 CLI，不是桌面全局默认策略。它只处理同一发行档案、同一游戏组件的两个启动器管理实例中由档案提供的顶层发行 Mod JAR。玩家自己放入的文件、已关闭的 Mod、附加集合占用路径、并排升级候选、世界和运行期生成内容都不自动加入。

同一摘要若已由另一发行登记，本试点保留当前文件独立，不借用另一发行的恢复来源。未来跨发行准入应把各成员的独立恢复证据与共用文件对象分别记录。

```powershell
ylmcl-cli sharing enable --data-dir DATA
ylmcl-cli sharing deploy --data-dir DATA --left INSTANCE_A --right INSTANCE_B --archive ORIGINAL.zip
ylmcl-cli sharing status --data-dir DATA
ylmcl-cli sharing detach --data-dir DATA --instance INSTANCE_A --file mods/EXAMPLE.jar
ylmcl-cli sharing leave --data-dir DATA --instance INSTANCE_A
ylmcl-cli sharing collect --data-dir DATA
```

原始发行 ZIP 必须是独立文件，路径由玩家提供。只保存引用与摘要，不为此长期另存一个 ZIP；请妥善保管原包，修复时可以用同内容的新位置。退出实例时先持久停止新增，每次最多拆 16 个文件条目，可重复运行。空间反馈区分卷当前可用字节、剩余文件逻辑复制量、实际文件分配节省和未回收对象；一批事务短时还需要独立的回滚快照。全局 `disable` 后用 `drain` 重复分批退出。用 `resume --instance` 可明确重新加入实例，但不会重置单文件退出选择。缓存清理不处置部署对象；`collect` 只收已知、无链接、身份和内容均仍匹配的锚。

完整退出时等到 `remaining` 与 `pending_finalize` 同为零：最后一批还要确认没有改名或禁用后遗留的别名，并移走实例的启动保护标记。此前若中断，可继续运行同一退出命令。完成后启动独立实例不再需要原共享池；全局与单文件退出选择仍保存在原设置中。

## 保护和错误处理

- 部署锚是由同卷验证材料独立写出的新文件。ACL 只拒绝普通的正文写入或追加，不设置会传播且可能妨碍替换的只读属性；原缓存、ZIP 与源对象没有同一文件身份。写保护不是同账户恶意程序的沙箱，拥有者可以主动改 ACL。部署对象及其他多链接文件不作为可信安装供体打开。
- 两道持久边界分开：先记录本批的预期对象和路径，再记录实际已封存的对象身份，最后才通过命名的私有暂存链接和原子替换发布。中断后按实际身份核对，不把已记录路径等同于已建链。批量退出走原有安装事务的独立恢复路径。
- 启动前检查仍在使用的部署对象身份、普通写入是否被阻止、已知别名数和 SHA-256。遇到污染或未知别名，不静默启动或继续复用。资源管理器正常替换成独立文件时，保留新文件，不自动把它写回锚。受管文件的禁用重命名仍只是重命名。
- 若玩家希望保存异常对象当前的字节，明确对单文件使用 `detach --keep-changed`，这不会将它变成可信来源。若选择 `repair --instance ID --file mods/EXAMPLE.jar [--archive ORIGINAL.zip]`，从验证过的原包独立恢复，始终保留旧字节到实例内 `.ylmcl/sharing-preserved/`，且不覆盖已被外部替换或附加层接管的对象。禁用文件修复后仍保持禁用。
- 监视只发生于发起操作或启动的短阶段，不引入驱动、常驻监控或游戏依赖的后台服务。显式 `status` 返回完整内容审计（`audited: true`）；部署和拆链返回已观测的物理关系和容量，不额外重读其他未修改 JAR。正式默认策略仍需整包启停、实际写入反例与独立迁出的完整验证。
- 现代 Forge 兼容验收暴露了压缩包成员发布的旧 Win32 长路径问题。解包复用存储层现有的名称替换规则；超过 MAX_PATH 的普通 DOS 路径有独立回归。

Windows 行为来源：[硬链接](https://learn.microsoft.com/en-us/windows/win32/fileio/hard-links-and-junctions)、[文件访问权限](https://learn.microsoft.com/en-us/windows/win32/fileio/file-security-and-access-rights)；真实兼容性警示：[Modrinth 原地补丁反例](https://github.com/modrinth/code/issues/7545)。既有容量基线见 [NTFS 写入边界](NTFS-MANAGED-SHARING-2026-12-10.md)。
