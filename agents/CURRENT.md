
# 当前交接

## 主仓：GPUI 双端迁移

`dev/main` / `main`。当前产品 `4c77ef09c5f1ab8e8c983656e48722f774103308`、归档分支整理 `86dafaf`，实例维护 `73e3968`，实例库虚拟化 `9d41d01`，目录发现 `2daf311` / 测试签名修复 `9411556`，原生实例个性化 `876e758`，本地 Mod `c6bfbb4`，实例设置和 ZIP `8c8bfd5`，共享实例保存 `1d366213c8ddd2ea9bc89193734232cb5719cab5`，原生无头测试入口 `b52abefefb86eff1a64fabc3a78690294edbcd8c`；`24a6204` 修正人物与服主终端刷新，`2bffa56` 共用建服调度，`ec76915` 恢复服务器库、预览接入和建服，`138ad38` 共用校验、扩展下载收据和变更通知，`3efd525` 恢复服主资源下载中心与待执行链路，`57884e6` 接通两种远程面板。用户原有 34 份改动文件和 2 份未跟踪 VersionArtwork 保留；三个锁文件的既有 rayon 未混入提交。无关联候选树，测试只用仓外隔离资料，未推送或发布。旧壳仍是默认与回退。

**已验。** 本机证据根 `lab/diagnostics/runs/gpui-native-pilot/download-center-240386b8/architecture-proof-21059168/`。当前工作树 Release 在 `final-intake-rerun2.log` 两个目录识别、取消及正式登记、按登记 ID 管理；原版快照、Paper、Modrinth Better MC 真发行版，精确版本从搜索带入且返回保留条件；提交默认禁用，未同意 EULA。任务历史只用回执夹具，读它不换服、显式管理才换。签名测试服的 `operator-proof-final.log` 用本机 Java 25 真正启动 26.3，终端指令、进入配置、返回后追上同一条日志，以及正常保存停服、交班、偏好与重开均过。早期实测脚本的错误、清理和恢复单列在同一目录；这次不为 F127/F128 的所有手工或无障碍环境签字。共享桌面宿主 4 项针对校验/控制/收据的测试通过，须外部凭据的 CurseForge 用例未跑；建服 IPC 代次测试通过，独立 Tauri 锁定检查通过。可复查 [服主协议和证据](../docs/GPUI-OPERATOR-INTAKE.md)。

**研究、构建。** [对标与性能记录](../docs/GPUI-NATIVE-PERF.md)包括 Zed/GPUI、Slint、GPUI Kit / Fast 的真实源码和回归证据；当前锁定 Kit 0.12.0 → GPUI Pre 0.3.15。Fast Windows Release 编译过但以 `0xC0000139` 退出，没切、没拿到同轨迹帧时间。非虚拟与虚拟 GPUI 目录在 144 DPI 的交互树峰值 60 对 6（非同负载，不外推 FPS/CPU）。用户已实操确认左下人物微卡消失，手感事项关闭；没有完成物理指针配对帧时间，不把人的感受换算成测量。提交版 `138ad38` 用独立归档、锁定依赖编译，证据 `committed-138ad38-build.log`，文件 `服主接入与建服体验/YLMCL-GPUI.exe` SHA-256 `0E85C2EDA64EDF2923F0F9F5E676A7BA07E855984F0EB10AD9877611D0B30B09`；真窗迄今跑的是前述工作树工件，不混称。玩家体验版仍在上一级 `下载中心与上下文体验/`，提交 `db560a7`。玩家启动类路径、25 项启动规划、十种包真 JVM 夹具证据 `launch-candidate.log`，不等于真实用户进入世界。

**服主资源下载已接通。** 旧签名版实操下载库、插件发行、模组、数据包，见 `operator-old-EIKkeQ/walk.json`。原生 `discovery-final-window.log` 从签名 Fabric 1.20.1 夹具的当前服带入版本和加载器，联网下载 Modrinth FerriteCore，校验 SHA-1 后只加入该服的待执行计划，未装进 mods；取消后文件不变，确认移除只删除本机副本，另以 `discovery-post-remove.log` 核实计划目录仍持有完全匹配 SHA-256 的副本。截图 `operator-catalog-b8e8a6cd/`，Clippy 与 Release 构建通过；`discovery-player-proof.log` 共用封面缓存后玩家五类资源、上下文选择、15/16 项和返回链路复验。真实外网暂停、完整依赖链、CurseForge 有凭据场景及数据包安装均不能由本次服主试验外推。

**远程面板已接通。** 本机回环证据在上述目录的 `remote/main-proof.log` 与 `remote/panel-84398f96/`。真实原生窗口经签名 IPC 分别绑定 MCSManager、翼龙；未授权默认只读。核对了 MCSManager 读取输出、摘要与本机配置另存、授权更新、停服取消/确认和 ZIP 归档；翼龙翻页选实例、仅按需读一次日志、仅发获授权的信号、按 ID 读取备份回执和局部解绑。最后备份大小/时间显示校正后锁定 Clippy/Release 通过，`remote/commit-window.log` 的重复宿主窗口测试在合成密钥输入环节不稳定，不能算另一次通过。不接真实服或真实凭据。见[远程面板协议](../docs/GPUI-REMOTE-PANEL.md)。

**验证策略更新。** `3e1f0b3` 记录人的细微体验反馈，未收到回复标待人工验收、不等；`33a67ca` 规定普通非游戏前台可以操作，游戏或无法确认的沉浸场景优先无头/按窗口捕获，重大系统交互改动再用隔离沙盒。规则见 [工程协议](../AGENTS.md#实现与验收)和[分层证据](../docs/UI-VERIFICATION.md)。用户澄清普通应用前台可正常切窗，游戏或不确定沉浸场景不抢前台；`c365934` 把沙盒重测明确用于高级动态视觉与审美审查，不当日常功能套件；`3e0bdb9` 补充按同条件实操片段评估触发、过渡、稳定到返回，不按页面凑截图。本机未找到 WinApp CLI / Windows Sandbox 命令，没有启用系统功能、启动沙盒或实测 WGC 捕获。原生面板的无头权限表单测试 `remote/headless-final.log` 已通过，不触碰宿主前台；`clean-headless-graph.log` 同目录保存独立归档的锁定解析证据，不是 Windows 像素截图。

**实例设置与 ZIP 导出。** 复用 GPUI 全局编辑器控件，沿引擎的实例 ID 保存内存、窗口、隔离、自动进服和高级启动选项。已有 Java 和登录方式独立保存；本次没有把旧壳的整份文档替换路径搬进原生端。同字段冲突则整次拒绝，不覆盖便签等独立更新。ZIP 用共享归档引擎，含清单和配置、不带存档、不覆盖已有文件；档案与回执由启动器而非当前页面持有。证据根下 `player-launch/engine-test.log`、`headless-player-final.log`、`clippy-final.log`：后端作用域及并发测试 1 项、无头实操 2 项、带无头特性的全目标 Clippy 通过。没有打开宿主前台、没有做出像素或主观验收的结论。产品 `8c8bfd5` 的独立归档锁定 Release 也已通过（`player-launch/clean-release.log`）；制品 `native-launch-and-zip.exe`，SHA-256 `A28ADBAB52F00E3DD0B8E1650B40C45143224D8AE50F9D094A3B3DC7B5DE2095`，未在宿主启动。详见[实例详情](../docs/GPUI-INSTANCE-DETAIL.md)。

**本地 Mod 工作台。** 产品 `c6bfbb4` 替换旧原生单行启停，接入搜索/筛选与批量、本地 JAR 导入、定位、详情、确认删除、确切来源的兼容更新和路由到原下载任务；同仓原有 `ylmcl-app/src/mods.rs` 的未提交修改未混入。证据 `player-mods/clean-headless.log` 是不含本仓未提交改动的独立归档，Windows 锁定无头 3 项通过：用户文件导入、筛选批量停用、取消/确认删除、旁边同名实例文件不变、共享目录不写、确认的更新候选文件 ID/发行版/SHA-1 不替换。`player-mods/managed-update.log` 的 3 项是当前树共享引擎本机回环，覆盖替换保留停用槽、损坏内容/禁用防护、事务收据恢复；不是原生视图从公网查到下载完成的端到端证据。锁定带无头特性全目标 Clippy `clippy-final.log` 通过。视口采用原生虚拟列表，共用有界封面图集；未在宿主开前台、未做像素或主观验收。见[本地 Mod 协议与边界](../docs/GPUI-LOCAL-MODS.md)。

**原生实例个性化。** 产品 `876e758` 在真实实例概览接入显示名称、简介、收藏、分类、自选封面/恢复自动和支持版本的游戏内信息；同旧端实例记录，按字段合并，在同字段冲突时保留草稿、不作部分写入。注册后尚未安装也能收藏和改类；原生实例行直接读持久化状态和引擎的自动分类，不再用安装目录快照决定收藏或在渲染时建索引。图片由既有封面接口授权、限制并按原优先级返回，首页与实例库只更新对应实例行，按 ID 不按显示名定位。证据根下 `player-presentation/clean-headless.log` 的独立归档 Windows 锁定无头 4 项（新个性化 2 项、既有实例设置与 ZIP 各 1 项）；`clean-legacy-cover.log` 的既有 PCL 目录/封面/身份共享回归 1 项；`clean-clippy.log` 全目标带无头特性通过。无头实际编辑和隔离资料读回，不等于旧 WebView 实操、真窗口像素、真实系统文件选择器或动态视觉验收。仅暂存了 `version_pools.rs` / `lib.rs` 中本次增量，原有封面媒体类型改动仍在工作区。见[实例详情](../docs/GPUI-INSTANCE-DETAIL.md)。

**原生目录库与发现。** 产品 `2daf311` 接入全部、托管和各目录来源（历史回退保存这一来源），接通手选添加、首次/手动已知目录扫描、深扫说明与确认、取消、候选确认、排除目录和读取重试。已知目录结果可在深扫运行中先用，深扫候选不自动登记；排除只隐藏、原实例 ID 和游戏文件保留。引擎发可合并的私有 Rust watch 通知，后台只有变动才读状态，原 WebView wire 不变；此版候选控件虚拟，后续常规实例行见下段。证据根下 `player-discovery/old-browser.log` 用运行中的旧版 Vite + 无头 Edge 真点界面，IPC 是受控夹具；300 版本首屏挂 13 行。`clean-headless.log` 是干净产品提交 2 个原生 UI/隔离登记流程：手选添加、错误/有效排除、恢复同一 ID、确认取消不发起整盘扫描、候选显式登记。`clean-engine-tests.log` 版本池回归 14 项，`clean-launcher-settings-tests.log` 设置/实例单测 23 项，`clean-clippy.log` 锁定全目标检查通过；后二者按测试签名修复补过的独立归档跑，产品代码相同。根 lib test 首次因已有设置函数签名落后失败，`9411556` 只修了两处旧单测调用；未改启动器设置产品行为。没有触碰用户前台、真实目录、真实整盘扫描或真窗动态。见[原生版本库协议](../docs/GPUI-VERSION-LIBRARY.md)。

**原生实例库虚拟化与行级操作。** 产品 `9d41d01` 复用原生变高 `ListState`，单一滚动面、未量测高度估计、可聚焦行保留，返回记实例 ID 和行内偏移。1200×840 同规模旧版无头浏览器 300 项首屏 13 行，干净原生无头 9 行，不据此估算帧率。详情内返回和 Alt+← 通过，测试在详情内插入记录后仍恢复原行/位置/焦点；另操作滚动、搜索。同名外部实例经真实更多菜单取消/确认删除，保留同根另一版本与共用存档；禁用确认前写入、丢弃删前的实例列表读回、清理该实例的历史详情。实例行直接走既有 ID 路径启动/继续安装，显示收藏、简介、同名路径、异常原因；这轮不申报真正公网安装或进入世界。证据根下 `player-library-list/clean-library-headless.log` 实例库 4 项（含目录发现 2 项）；`clean-instance-headless.log` 相邻个性化、启动设置与 ZIP 4 项；`clean-clippy.log` 全目标锁定检查通过。未开宿主前台、未运行沙盒或捕获像素。[原生版本库](../docs/GPUI-VERSION-LIBRARY.md) · [导航与无头帧边界](FAILURES.md#f133--从实体回调重入导航读取或只绘制而未推进下一帧)

**文件来历、修复材料与并排更新。** 产品 `73e3968` 从实例概览接通旧版三个维护入口，继续调用同一引擎：发布和相对路径查询，原包选择/补回预览与令牌，已登记的平台发行和兼容文件，候选指纹、三方差异、选择继承及并排创建。选择器沿用部件规则，证据长表只画可见项；确认交给现有持久任务或引擎事务，不创建第二个安装队列。证据根下 `player-maintenance/clean-maintenance-headless.log` 干净无头 3 项（真实发布记录、相对路径边界、原包拒绝/过期计划/只补缺件；真实候选预览生成绑定，实际本地导入器复验替换拒绝、并排 ID 和不复制存档）；相邻实例 4 项及全目标 Clippy 在独立归档通过。并排测试没有实跑公网发行、官方游戏安装与原生任务详情跳转；没有开启真窗、抢前台或实测动态。见[实例维护协议](../docs/GPUI-INSTANCE-DETAIL.md)。

**长桥及社区精读。** 已确认作者公开 Technical VP 头衔、长桥维护 `gpui-pre` 发布链、Fast 独立演进；查看 Lite 固定源码、Kit 对话框 Issue/PR/diff 与实装 Root、Fast Allsum 回归、NSH 源码的局部刷新及非激活测试窗、社区 Irori 队列。详见[后续复用的读法及边界](../docs/GPUI-LONGBRIDGE-READING.md)。另对照历史 Fast 与 Pre 的 PE 导入表，Fast 独有的 `user32!IsWindow` 实机有导出；不是同源比较，也没有定位加载器失败。仍使用 Pre。

**Windows 实例启动脚本。** 产品 `4c77ef0` 在实例「导出」并列提供 ZIP 与启动脚本，独立保存回执、不覆盖已有文件。使用 `--launch-instance=<ID>` 和明确资料目录，原生入口不创建窗口、不扫描、不改首页，不会无效时回退启动其他实例。两个桌面壳共用等待 JVM 与转交实际退出码的逻辑。隔离复现旧 UTF-8 路径在 CP 437 下打不开，新脚本在解析中文和特殊字符后恢复控制台代码页。证据根 `player-launch-script/`：`clean-release-script-resume.log`、`clean-release-subsystem.log` 为干净 GUI 子系统发行版 cmd → GPUI → JDK 25 夹具的退出码 37，核对目标实例、会话、默认项保留以及无效/缺失路径的拒绝；`clean-launch-compatibility.log` 是 25 项启动计划/classpath/安装对照及十种分发格式（含有图、无图，共 20 次）JDK 17 真 JVM。仍不把夹具当真实 Minecraft 游戏窗口或进入世界。同一干净基线的入口解析 2 项通过；等价合并归档入口条件的 `86dafaf` 复验 `clean-headless-export-final.log` 的 ZIP 与脚本保存 2 项、`clean-clippy-final.log` 和 `clean-tauri-check.log` 均通过。GPUI 失败仅标准错误和退出码，尚未迁入旧壳桌面失败弹窗。 未抢前台或做视觉动效审查，见[协议及验收](../docs/GPUI-INSTANCE-DETAIL.md)与[反例](FAILURES.md#f134--windows-启动脚本要实际经过-cmd-与-jvm-两道边界)。

**玩家进程状态与诊断修复。** 主仓 `dev/main`、`main`，产品 `a4d659faff9a5f1854a32c7e156dbc3771e5b534`。真实进程退出不再被历史 `started` 回执覆盖；查询失败标明未确认，旧端自动重查，原生诊断可见且状态未结束时才定期仅读会话，本地会话启动和结束定点刷新。两壳仍沿同一个会话协议；服主端是独立管理器进程协议，本次不改。GPUI 已接全局/单实例启动前命令失败 → 同作用域编辑 → 保存返回该次失败 → 显式重试生成新尝试，保留首页选择和原记录。未纳入已有 36 个未提交改动，未推送或发布。

证据根同上，子目录 `player-diagnostic-repair/`：`status-runtime-unit.log` 隔离归档与此次引擎增量的 7 项运行状态回归（含 Windows 真退出码 259）；`status-launch-compatibility.log` 25 项启动规划与十种分发格式合计 20 次无窗真 JVM；`status-legacy-build-final.log` / `status-legacy-browser-final.log` 本工作树旧前端构建及浏览器 IPC 夹具中「运行→查询中断→自动恢复并解除运行提示」。`status-native-final.log` 同一工作树的两条 GPUI Kit 无头路径，分别修全局、修实例；均实启 JDK 17 夹具、验证运行与退出两态和同一目标。有隔离 Release 候选窗口启动，但桌面工具两次返回 `foreground window did not report a process id`，未完成真窗点击、捕获、动效或视觉验收；Debug 启动栈溢出，未证实根因。用户明确非游戏时**默认直接做真实前台 UI 验证**，见 [工程协议](../AGENTS.md) 与 [桌面验证](../docs/UI-VERIFICATION.md)。

**设置交互与偏好迁移。** 主仓 `dev/main` / `main`，产品 `4b7780b0c012a9bb654326fb11d45e3885e8efda`。玩家全局与实例内存恢复策略并列、滑动＋精确输入＋常用档位、容量上下文与实例分配比例；固定并发恢复双输入，限速恢复常用档位＋字节/秒，下载来源宽窗并列。确认前只改草稿，拖动不落盘。偏好备份读取旧版 JSON、预览、确认与另存，不转移凭据、实例或命令；旧版页面保留新备份未包含的工作台字段。独立的服主堆参数及个人媒体不是本批覆盖。[交互动机与缺口](../docs/GPUI-INTERACTION-PARITY.md)

**这一批实际验收。** 仓外 `lab/diagnostics/runs/gpui-native-pilot/settings-design-parity/`。旧版 Windows 工件与原生 Release 都真实开窗，实际拖动、设 `4097 MiB` 并保存，回读各自隔离资料。原生另操作 6 GiB 档位、11 个并发、20 MiB/s 档位与其字节值；并发和限速保存读回。最终候选重新开窗核对群系滑条及文件／列表来源的并列，在 1283×823 画面显示已保存的 `4097 MiB`。工件哈希及落盘值见 `foreground-persisted.json`。工作树锁定 Release 构建和设置 UI 无头 3 项、备份模型 1 项、旧壳 TypeScript 通过；备份文件选择/取消/应用是无头交互，未单独做真实系统选择器验收。未验证所有尺寸、主题、动态手感或所有页面。保留 36 份已有未提交，未推送或发布。

**服主启动参数。** 产品 `1dc35a2a5fc8018471b0f6e16e75cc982d2f814f`，主仓 `dev/main` / `main`。每个本机登记服的可视堆内存、精确输入和原文共用独立草稿；Aikar 预设显式、冲突不写；新签名套件在同服调度锁内核对基线，只保存 JVM 字段，下次开服生效。旧套件仍能读并保存，原子比对只在新版管理器可用。Java／核心选择并列，保留旧 Java 操作边界。文档：[服主 JVM 编辑与协议](../docs/GPUI-SERVER-JVM.md)。

证据在 `lab/diagnostics/runs/gpui-native-pilot/operator-jvm-parity/`。前台用签名隔离服实拖滑条到 9338、精确输入 4097、拒绝 ZGC 冲突、切到原文并保存；`foreground-persisted.json` 验证保存前未改盘、保存后只有 `-Xmx` 改到 4097，引用文本、`-Xms2G`、ZGC 保持，管理器状态仍 `stopped`。最终 Release（哈希 `final-window.sha256`）重开同一夹具，1283×823 真窗核过 Java／核心并排、可视／原文双页首屏保存区与读回的 4097。锁定共用解析器 2 项、套件既有语法 1 项、套件字段比对 1 项、GPUI 无头交互 1 项及签名夹具准备通过；`launch-compatibility.log` 25 项启动检查、20 次真实夹具 JVM。未开真实服、未测试旧签名包并发写入、未覆盖窄窗和原文高亮；保留 36 份原有未提交，未推送或发布。

**不满足用户的停止条件。** 继续迁移首页个人媒体与取景，并核对其余交互分支（含服主启动页的原文着色、Java 选择全量对照）。各资源权限组合、所有可达界面、窄窗、焦点/键盘、真实账号和进入游戏世界尚未全量验收。旧端仍为默认/回退。范围见[全量对照](../docs/GPUI-PARITY.md)。先补主体再精修；明确视觉问题主动验，细微手感按人工反馈，不等待反馈阻塞其他工作。

## 上一份桌面体验制品

主仓 `dev/main`、分支 `main`。产品 Java 选源 `b4afb3e74cdeaec3bd5d7daa8dc4688319d1e381`，干净构建所需的深扫代码位置修复 `fd767ce1d35b4a466cbe66d3c6b6e70f91bbf4d8`。Windows x64：Temurin 在 GitHub、清华、中科大和南阳理工之间按 ZIP 短样本排序，自动补装另以 Azul Zulu 同大版本正式版参与；手动选定发行版不换厂商。共享下载/续传与校验，原有兼容本机 Java 优先。服主建服准备 Java、玩家和加载器安装共用自动入口；未跑真实完整建服或进入 Minecraft 世界。详细边界见 [F120](FAILURES.md#f120--java-的单源慢路与厂商-api-的近似大小)。

**验收。** 独立树 `../trees/java-source-verification`，分支 `codex/java-source-verification`，HEAD `83a04a32dc236170f735b7f1de64503e71dffc78`，与产品 `fd767ce` 文件内容相同，干净。32 项 Java 回归、17 项扫描回归、启动规划和 20 次真实测试 JVM、版本库 Edge 回归、公网 Java 8 自动选源至安装约 12 秒并执行 `java -version`、独立执行经官方 SHA-256 校验的 Zulu Java 8。3 个国内镜像完整 ZIP 均符合 Temurin 官方 SHA-256。证据统一在 `lab/diagnostics/runs/20261204-java-sources/`。

**交付。** 优化桌面制品在 `lab/history/java-source-20261204/Java 智能选源版/`，独立资料快捷方式不写用户现有资料。旧 Java 任务和存档未改；其他未提交文件、现有候选及未提交并行候选说明都保留。未推送或发行。深扫及统一诊断的前一轮证据和制品仍见 `git show ababba1:agents/CURRENT.md`。

## 本机验收与历史

- 本机开发总目录为 `<workspace>`，当前主仓是 `dev\main`。日常只使用这一棵工作树。有并行任务才在主仓之外新建关联树，结束后留 Git 引用、独有成果和必要证据。
- 当前体验在总目录的 `lab\experiences`；朋友提供的私有配置只作回归输入，独立于可重建的源码。服务端样本、存档和签名材料均不进 Git。开发者无需持有这些私有材料也能执行常规检查。
- 上一份完整状态和各候选 SHA：`git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:agents/CURRENT.md`。旧报告的本机路径保留当时含义，迁移映射由本机总目录的索引说明。
- 当前产品的边界仍见[路线](../docs/ROADMAP.md)、[世界回退点](../docs/WORLD-POINTS.md)与[失败案例](FAILURES.md)。历史材料只存 Git，不复制到当前主工作树，见[历史索引](../docs/archive/README.md)。

整理验收：从工程整理提交 2ed70b1 的独立浅克隆执行仓库检查、锁定依赖安装、工作区 Rust 检查、原生前端与 Windows 桌面壳构建、前端单测及浏览器回归。历史归档可选校验覆盖 90 项来源、87 份去重原件；常规构建不读取历史提交。服主配置样本、两份回退点记录及玩家体验窗口在新路径另验。

## 工具链

- 主仓 `dev/main` / `main`，迁移对照基线 `7e7670c` 加原有未提交代码；未建候选树，未提交的产品改动及两份锁文件原样保留。CI 固定 nextest `0.9.152`，适用于根 Rust 与独立 Tauri，4 路、零重试、分工作区 JUnit；另跑 doctest，不改真 JVM、故障注入和前端入口。`jq 1.8.2` 仍是可选工具。
- 同机隔离构建验证：根 Rust 944 通过、13 忽略，独立 Tauri 18 通过、1 忽略；与旧 `cargo test` 逐用例名和忽略状态一致。根串行测试程序报告耗时合计 141.25 秒，nextest 执行阶段 44.14 秒，均不含编译；两边 doctest 通过，native 前端构建、单包正式入口和仓库检查通过。全量 fmt 在原有 Rust 源码上失败，未为通过检查改动产品；GitHub Actions、原生真窗和真实游戏未执行。共享旧目标目录曾错误引用源码中已不存在的枚举成员，隔离目标目录后未复现。
- `cargo-deny 0.22.3` 独立审计根与 Tauri 的 Windows x64 依赖图。两边来源和禁用策略通过；拒绝 crates.io 的本机反例返回来源检查失败。直接拉公告库超时，使用官方 RustSec 提交 `7720381ba9643c278c87f0a39c94c5e129d1522d` 的归档离线扫描，根发现 `libsqlite3-sys` / `url` 安全公告，Tauri 另有 `cookie`；CI 只报告公告，未添加忽略或调整依赖。两边许可证清单已输出，未设分发许可证门禁。日志和报告在 `lab/diagnostics/runs/20261205-122352-rust-quality/`。

### GPUI 本机开发

- 主仓 `dev/main` / `main` 的产品、依赖和锁文件未改，未建立候选树。独立开发实验目录 `lab/tooling/gpui-kit-0.12.0/` 固定 GPUI Kit `0.12.0`、GPUI `0.3.15` 与 Rust `1.100.0`（含 Rust Analyzer、rustfmt、Clippy 和 rust-src）。入口 `gpui-kit-smoke/dev.ps1` 按需初始化 x64 MSVC / Windows SDK 和 VS 自带 CMake；主仓默认 Rust `1.99.1` 和全局 PATH 未替换。1.99 的 GPUI 宏构建失败与新工具链的成功证据分别留在上述实验目录。
- 已安装 Longbridge 同一发布提交 `7fa360ad951364126c9d76b4842e2765b054c19f` 的 `gpui-kit` 和 `gpui-kit-design-guides` 用户级 skill。安装前静态审查与安装后逐文件校验覆盖 29 个 Markdown 文件；不包含可执行辅助脚本。Windows 锁定构建、依赖来源检查和示例格式检查通过；真窗口记录按钮从 1 到 16 的事件，关闭后正常退出。详见实验目录 `README.md`、`verification.txt`、`native-run.log`。这是 GPUI 验证样例，不是 YLMCL 玩家端或服主端迁移，也未测试其他平台。
