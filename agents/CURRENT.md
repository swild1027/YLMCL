# 当前交接

## 主仓：桌面双端迁移

产品与验证的上一份完整交接：`git show 6cad6338b4f55411bfb559668406ee8664899a54:agents/CURRENT.md`。从 [GPUI 对照](../docs/GPUI-PARITY.md)核对未迁移的交互和验收矩阵。旧壳仍是默认入口及回退。

已交付的原生范围涉及实例库、安装与下载中心、服主接入/建服、远程面板、实例设置、桌面启动脚本、诊断重试、服主 JVM 参数、本机首页图片与主页内容、背景音乐、旧媒体的显式迁入、更新公告、可携偏好备份与六组恢复默认；不同提交的真窗、回环、无头、真 JVM 与对应工件须分别看完整交接。未完成或未验项仍含启动器其他个人场景、服主原文着色与 Java 选择对照、双端状态和权限组合、窄窗、真实账号和实际进世界。未以自动化推断主观手感。服主堆参数的签名真窗及 4097 MiB 保存证据见[服主 JVM](../docs/GPUI-SERVER-JVM.md)。

首页取景产品 `9c45c7bfbd8167c1a1a5045fdc660b7738aaff1a`，`dev/main` / `main`。支持独立入库、拖动／细调、铺满／保留整图、同一裁切下对照无效果、显式应用和取消，本机图片限额、方向和副本独立管理。证据位于仓外 `lab/diagnostics/runs/gpui-native-pilot/home-scene-parity/`：旧版选择合成图后拖动并取消，首页不变、图库保留副本；原生候选真窗通过预备图库实操，拖动至 74/24、模糊 5、对照不改参数、应用并进首页，之后切换保留整张再取消，磁盘仍为已应用的铺满构图（`foreground-before.json`、`foreground-applied.json`）。交付 Release 真窗重开已显示保存的画面（`release-delivery.log`、`delivery-window.sha256`）。原生系统选择器出现，但桌面工具未完成文件名操作；直接选图、取消不留副本和只入库仍由 `headless-delivery.log` 的 2 项覆盖。详见[首页画面](../docs/GPUI-HOME-SCENE.md)。原有 36 项未提交保留，未推送、未发布。

图库产品 `6031e988d334c3dbebb89ae95f047b7dff261d19`：补文件夹入库、按图片条目的重关联、先确认再移除图库副本、仅在切入首页时轮换；旧原图不改，共用页面入口控制轮换。证据在 `lab/diagnostics/runs/gpui-native-pilot/home-library-parity/`：锁定 Release 与 4 项针对性回归通过；Release 真实窗口核对 A → B → A、同页重复点不换、移除确认取消，`foreground-persisted.json` 留存固定图、取景和两份副本未改的读回。系统文件/目录选择器没有单做真窗完成导入；入库、关联与移除的文件断言通过隔离测试。未推送或发布，36 项既有未提交未归入。

背景音乐产品 `faa8875da967b5e8fd9aa374ecdb8f8cd4ca397d`：玩家原生外观设置可导入、选播、暂停、下一首、重新关联、移除本机副本、设置音量／随机／自播／游戏停复播；播放线程和意图由工作区持有，不随窗口停放销毁。证据在 `lab/diagnostics/runs/gpui-native-pilot/background-music-parity/`：锁定候选元数据（独立暂存树，无原有 lock 的 rayon 差异），3 项媒体存储及会话事件测试，另以静音 WAV 实接 Windows 默认音频设备，核对播放位置前进、暂停稳定、从原位恢复。锁定 Release 成功（`release.log`），Windows 前台实操「设置 → 外观 → 背景音乐」播放、暂停、下一首，观察到设备确认后显示曲目 1、暂停后恢复播放按钮、切换后显示曲目 2；隔离资料最后留在静音暂停状态（`window.sha256`）。会话联动为模拟启动事件和真实会话报告查询，没有在真 Minecraft 会话中测音频。详见[背景音乐](../docs/GPUI-BACKGROUND-MUSIC.md)。36 份已有未提交保留；旧壳未更改，未推送或发布。

媒体迁入产品 `5a8f9afaa877b40ca8abb5e6bf24413161cffe99`：旧 Tauri 壳从自身 IndexedDB 导出图片与背景音乐包，GPUI 在维护页只读预览并在确认后追加副本；可选迁入取景／轮换及播放偏好。证据在 `lab/diagnostics/runs/gpui-native-pilot/legacy-media-parity/`：native-mode 前端构建、Tauri 锁定 Debug 构建、GPUI 锁定 Release 构建均通过；实际 Tauri WebView 的导出与 Edge 的导出 SHA 相同。GPUI Release 前台用系统文件选择器打开 Tauri 生成的原件，预览一张图片、一首曲目和一项缺失；选两项偏好后完成迁入，外观页显示已选轮换图及未播放曲目。磁盘读回取景 31/62、保留整张、轮换启用，音乐 0%／自播等偏好，图片副本哈希与原件相同（`foreground-persisted.json`）。两项定向回归覆盖取消不写、重导不重复、越界长度拒绝（`native-from-tauri.log`）。旧内置蓝夜场景不在本轮迁入范围；大库压力和人工手感未验。旧壳仍默认，未动真实资料，不改他人 36 项未提交，未推送、发布。见[媒体迁移](../docs/GPUI-LEGACY-MEDIA.md)。

更新与公告产品 `a73674d353a5e9511414b6c3e3348451c856b142`：独立订阅正式版、快照与启动器新版，公告三档，自定义 HTTPS 清单，启动／周期／立即检查，玩家端实体持有状态、非玩家模式停止，历史基线和同源去重。使用两个现有 AppService 读取入口，不自动安装。证据在 `lab/diagnostics/runs/gpui-native-pilot/notices-parity/`：旧 Tauri WebView 与 GPUI Release 前台选择相同订阅并实查；都返回 26.3 与 26.4-rc-1，明确报告无发行者源，拒绝保存 HTTP 地址。最终 Release 用空历史和已选偏好启动，不点检查便读回两条，磁盘建立同一基线（`final-automatic-persisted.json`）；验证本地发布时间和字段旁报错。3 项最终定向回归通过（`notices-tests-final.log`），含真实回环 Minecraft 读取及合成发行者清单。公网合成清单请求被运行策略拒绝，不绕过；正式发行者 HTTPS 成功回执、可见自动新公告提示、四小时长周期未在真窗联测。通知偏好备份／分组恢复未在本轮接入。旧壳仍默认，原有 36 项未提交不变，未推送或发布。见[更新与公告](../docs/GPUI-NOTICES.md)。

主页内容产品 `0463652b1b7ee54f322d3d109066ba552e620561`：补三种预设、栏目显隐和优先级、独立的首页留言、旧版 `ylmcl-home/1` 导入及复制、显式 HTTPS 订阅与保留上次配置。旧 Tauri WebView 实操「发现资源」「只看启动」和文件导入；同一文件经 GPUI Release 前台及系统选择器载入，资源区置于启动卡旁、实例区下移，留言完整；单独验证「只看启动」显示启动和管理动作，模组入口继承 26.3 实例及版本。主导航返回正确，测试中的标题栏后退与 Alt+左未证实返回，作为后续导航局部反例留存。三项定向回归通过（`layout-tests-final.log`），候选真窗 HTTPS 失败前后的配置相同（`foreground-persisted.json`、`after-subscription-failure.json`）；最后仅调整错误提示位置再通过锁定 Release 构建（`release-delivery.log`）。重启带预置失效订阅的最终隔离构建被运行策略拒绝；真实成功订阅、启动自动拉取的正向真窗和小于 1060 的真窗未验。证据在 `lab/diagnostics/runs/gpui-native-pilot/home-layout-parity/`，见[主页内容](../docs/GPUI-HOME-LAYOUT.md)。没有改变旧默认壳，原有 36 项未提交保留，未推送或发布。

标题栏与导航产品 `be620610315f68ff40a90c7041891525c6194bdc`：客户端支持标题文字、靠左或居中、图库小图及五项导航显隐；F12 临时恢复、不写盘，快捷入口保留。双端共享 `occlude` 的 caption 命中隔离，不覆盖中间拖动区。证据在 `lab/diagnostics/runs/gpui-native-pilot/chrome-parity/`：旧 Tauri 真窗使用相同标题和图片，实际验证隐藏、F12、设置快捷键；GPUI 真窗验证同一配置、F12 两次、隐藏设置后通过快速前往进入与磁盘读回（`foreground-persisted.json`）。上轮后退反例已真窗复测：进入模组目录后，标题栏后退与 Alt+左右均实际返回/前进。未装套件的服主真窗通过标题栏打开并关闭扩展抽屉、切回客户端；未在本轮运行服务器。另发现设置子控件卸载后快捷作用域可能失焦，补了回落；交付 Release 构建和两项最终定向测试通过（`release-delivery.log`、`chrome-tests-final.log`），最终焦点修复未再开真窗。见[标题栏与导航](../docs/GPUI-PLAYER-CHROME.md)。

用户要求测试完成即关闭测试进程。本轮已按专用工件路径核清并关闭 19 个隔离测试进程，复查无相应启动器及隔离 WebView 子进程；未处理正常应用、游戏或其他任务。以后不把留窗口当证据，详见[桌面验证](../docs/UI-VERIFICATION.md)。

工作台备份产品 `319123266562fc4a9749c6bcf66e20731b490545`：旧版 v1 文件现在可预览、比较并应用原生主页布局、画面取景、标题栏导航、背景音乐和通知偏好。保留本机正在使用的布局订阅与发行地址、已见历史、两种素材库和初始缺省字段；图片编号只选本机已有副本。冲突预检，每组用原租约比对，失败后逆序恢复可安全恢复的组，不覆盖其他窗口的编辑；不把跨文件恢复说成断电原子事务。四项定向回归（含 GPUI 无头打开真实预览并取消、确认、检查落盘）与锁定 Release 构建通过，证据在 `lab/diagnostics/runs/gpui-native-pilot/workbench-backup-parity/`。按用户要求未开前台测试窗口；系统文件选择器与新差异预览的真人视觉验收未做。见[工作台设置备份](../docs/GPUI-PREFERENCES-BACKUP.md)。

分组恢复默认产品 `0fbb494a1d779b82a545a4a9c072604b3cc23b7e`：旧版六组全部接入，使用通用预览与冲突保护。全局游戏默认值用完整引擎契约重置（包括局部字段以外的全局 Java、参数和命令），不走便携备份的有限字段；暂停背景音乐仍需确认，下载位置复位不移动已有内容。五项后台定向回归通过（含六组实际持久读回、画面/音频副本与实例保留、并发命令不被覆盖、无头真控件预览/取消/应用），锁定 Release 通过。证据在 `lab/diagnostics/runs/gpui-native-pilot/settings-reset-parity/`，见[备份与分组恢复](../docs/GPUI-PREFERENCES-BACKUP.md#分组恢复默认)。未开前台测试窗口，实际出声暂停与真人视觉未验。

建服交接产品 `f4178dbdafa98ae8b11a5458e1cb2632d53f09bf`：双壳宿主可与新版签名套件协商短回执；管理器认领后持有任务租约，活动任务阻止退役，旧协议同步兼容。GPUI 接入观察器在窗口重建时重绑。后台两项共享建服回归、签名 QA 夹具准备和锁定 GPUI Release 构建通过。无游戏时在隔离资料前台真实点击“继续创建”，用登记锁延迟完成；关闭桌面时原桌面 PID 已退出、第 2 次任务仍在发布阶段，签名管理器仍存活；锁释放后完成、重开读到一个已登记的离线服务器。夹具核心未改、`eula=false`，没有实际下载安装核心、接受 EULA、启动 JVM 或走遍暂停下载；冷启动重开和同进程停放重建仍分别看证据。证据在 `lab/diagnostics/runs/gpui-native-pilot/creation-ownership-parity/`（`shared-creation-tests.log`、`gpui-signed-build.log`、`final-receipt.json`），全部测试进程已退出。详见[建服交接](../docs/GPUI-OPERATOR-INTAKE.md#建服任务交接与重开)。

最新前端测试偏好：主动选择能证明同一行为的最快方式，能用 GPUI Kit 无头、已有专用自动化或更快的接口验证就不使用 Computer Use。仅真窗依赖再打开隔离窗口；非游戏时可前台，有游戏进程或无法确认时转后台。结束关窗并复查专用进程；见[桌面验证](../docs/UI-VERIFICATION.md)。

试恢复副本回正式服产品 `c89aa743eb64baf355d91be232c420ddb749ba84`，`<workspace>/dev/main` / `main`：原生可把单项插件或配置加入正式服草稿，确认明示原服目录与目标，不写正式服文件或启停服务器。原生和旧 WebView 都用同款合成配置在签名真窗实操；新壳取消无草稿，确认后原服恰好一项，两边草稿字节一致、正式服原文件哈希不变。最终候选实点空稿到扩展库存、下载中心（保留副本目标），并看到来源备份与原正式服。锁定 Release、管理器定向回归通过（另覆盖 JAR、重试、冲突、过期修订、运行中拒绝、拒绝整服配置）。未启动 JVM；细微手感不由自动化签字。证据在仓外 `lab/diagnostics/runs/gpui-native-pilot/trial-promotion-parity/`，所有专用进程已退出。见[试恢复副本与正式服草稿](../docs/GPUI-OPERATOR-INTAKE.md#试恢复副本与正式服草稿)。

试恢复进游戏核对产品 `e5f985fcb1adb0f5c5d8a346f046e7ff1d3c89ed`，`<workspace>/dev/main` / `main`：按副本与运行代次绑定 `confirmWorldCheck`，区分就绪与人工结果，备份列表正确解释带备注的记录。旧 WebView 真窗写入合成试运行的备注，GPUI 前台从同一资料读回并在原备份的副本列表看到「服主已在游戏中核对」。GPUI Kit 无头签名集成取消不写、提交读回通过，管理器和格式错乱降级回归、锁定 Release 通过。证据在仓外 `lab/diagnostics/runs/gpui-native-pilot/trial-world-check-parity/`，未实际运行 JVM 或进世界，所有专用窗口和进程均已退出。详见[运行核对](../docs/GPUI-OPERATOR-INTAKE.md#记录进游戏核对)。

本机客户端关联及直连产品 `73b2f962e5f11100e0a9c971924042dbd1c7baa5`，末端可见实例和恢复规则 `c7f8787663648be02a2ef9d18faf7a1623457e96`，`<workspace>/dev/main` / `main`。运行概况和工作台从同一签名关联读写，在实际运行代次和端口上复用共享启动，旧壳修正规范 `game` 版本 ID。旧 WebView 前台看过关联控件，GPUI 前台验证空态、实际勾选及放弃无落盘；签名无头真实 UI 保存两项、停服/错版不启动、匹配项由两个真实合成 JVM 建立 TCP 回环，实例的常用地址和服主配置不变（最终 `verification.json`）。JDK 17 启动兼容（启动计划及格式 JVM 矩阵）、过期关联和当前端口回归、旧壳 TS 类型检查、锁定 GPUI Release 均通过。未测试真实 Minecraft 握手/进世界。证据在仓外 `lab/diagnostics/runs/gpui-native-pilot/local-client-join-parity/`，所有专用进程已退出。见[关联本机客户端](../docs/GPUI-OPERATOR-INTAKE.md#关联本机客户端并直连)。

工作台显示和终端命令产品 `8ed23ebd70817c53916ae6f0646f58268ff1229a`，`<workspace>/dev/main` / `main`：恢复默认只改显示和顺序；按服务器保留快捷命令草稿，修订比对保存；终端快捷键只填入，显式发送后才计入每服最近 50 条历史，↑ / ↓ 可回到未发草稿。双壳前台实际重置并读回其他已存项不变；原生前台核对离线状态。签名真控件无头测试把合成 JVM 的标准输入验成恰好 `say test|shortcut` 一条，另核对快捷填入不发、保存与重置分离、按键找回草稿。管理器及原生定向回归、最终锁定 Release 通过。证据在仓外 `lab/diagnostics/runs/gpui-native-pilot/operator-workbench-parity/`，所有专用进程已退出，未启动 Minecraft 或验真人 IME。见[工作台与快捷命令](../docs/GPUI-OPERATOR-INTAKE.md#工作台显示与终端快捷命令)。

本机解除管理产品 `afe3f4d369e8a97c44ff66e70475aab2dfb7123e`，`<workspace>/dev/main` / `main`：同名确认显示简短区分标签及完整目录，管理器确认后才返回库，重新识别不等于重新接入。后端回归覆盖预约、登记租约、同名隔离、原目录和档案保留及目录移走后的清理。GPUI Kit 无头签名集成实走合成 JVM 运行、停服、预约阻止与取消、确认取消、解除及用原目录重接；原 ID、备份和维护草稿均读回。旧 WebView 前台确认入口，GPUI 最终 Release 前台核对确认和取消，未用宿主 UI 执行移除。证据在仓外 `lab/diagnostics/runs/gpui-native-pilot/local-detach-parity/`，所有测试进程已退出，未运行 Minecraft。详见[解除管理](../docs/GPUI-OPERATOR-INTAKE.md#解除本机服管理与重新接入)。

扩展环境工具和玩家入服声明核对产品 `15b059298522e23c75584182b57ed7823e60ec0c`，`<workspace>/dev/main` / `main`。原生服主扩展页接回文件三方对照、依赖排查建议和显式入服声明，玩家实例模组页可粘贴声明并只读核对。签名无头集成实走两端：公开摘要无路径、本机快照有相对文件名、差异分类、展开分组、跨工具保留草稿、保存并复制，玩家拒绝把磁盘摘要当声明、正确报告真实声明缺项。没有修改 Mod、插件或启动 Minecraft。执行 8.41 秒（不含编译），锁定 Release、管理器公开摘要与共享比较回归通过。本轮未用 Computer Use，全部隔离管理器已退出。证据 `lab/diagnostics/runs/gpui-native-pilot/server-environment-parity/`，见[两端流程](../docs/GPUI-OPERATOR-INTAKE.md#扩展环境对照副本排查与入服声明)。

开黑对单与公开下载清单产品 `caf80ab58499e99bf92e976d56fc425b0fe3c601`，`<workspace>/dev/main` / `main`。实例概览接回本机清单预览、保存和朋友文件比较，三种用途共用窗口；入服声明接收仍可从模组页直达。公开下载清单沿共享预览令牌导出，手动项不被臆测为下载。GPUI Kit 无头实操概览入口，注入选择和取消，验证带 UTF-8 BOM 的朋友文件可比、已有文件不覆盖、公开包产物不含合成私有本体、切回对比仍保留结果及原有声明页可核对。执行 2.51 秒（不含编译）；锁定 Release、共享引擎的匿名 Mod 手动项和公开引用回归通过。本轮无 Computer Use 或真实系统选择器，未启动 JVM，无专用进程残留。[对单说明](../docs/GPUI-INSTANCE-DETAIL.md#开黑前对单)，证据 `lab/diagnostics/runs/gpui-native-pilot/player-checklist-parity/`。

游戏时刻与首页取景产品 `ca456070ad79dfb63d1a1f0fd826584afbbf0e5f`，`<workspace>/dev/main` / `main`。实例概览恢复三项快捷操作的层次；相册沿共享 `PinMoment` / `ListMoments` / `MomentImage` 读写，按需显示一张图，只有显式应用才写首页图库。GPUI Kit 无头操作真实组件和引擎：仅便签、仅截图、取消/移除附件、重新打开与翻看旧记录、严格按实例隔离；移除原始夹具后依然可取景，取消不写、应用才更换，已有取景和对单回归一起通过。3 项执行 2.29 秒（不含编译），锁定 Release 通过。未开桌面窗口、未验 OS 选图或实际动态；无专用测试进程残留。[游戏时刻](../docs/GPUI-INSTANCE-DETAIL.md#游戏时刻)，证据 `lab/diagnostics/runs/gpui-native-pilot/player-moments-parity/`。

玩家 Mod 分组副本诊断产品 `46db7dc3f555227bac0f045f06c2b832a8e1e4d4`，`<workspace>/dev/main` / `main`。运行与诊断接回建议分组、完整基线、单组副本、刷新真实结果和复现后细分；计划和读回绑定实例与令牌。GPUI Kit 无头用两个合成 JVM 在界面拿到不同真实退出码，前置保留、原世界不复制、原 Mod 和首页选中不变；另用 100 毫秒短观察期限验证未结束进程不被关闭、自然退出后刷新取回同一条回执。修复退出探测早于回执的竞态及跨启动器 PID 的历史排序。无头执行 2.89 秒（不含编译），锁定 Release、启动计划和分发格式真实 JVM 矩阵、历史排序通过；未进 Minecraft 或开桌面窗口，全部测试进程已退出。[Mod 副本诊断](../docs/GPUI-INSTANCE-DETAIL.md#在独立副本里排查-mod)，证据 `lab/diagnostics/runs/gpui-native-pilot/player-mod-trials-parity/`。

蓝夜营地与实例窄景产品 `544001ba594329e6fdab4ab622d3c67956d456b6`，`<workspace>/dev/main` / `main`。原图随程序编入，选择、再次取景和恢复山谷不动图库；实例标题右侧随已显示的首页画面裁切并渐隐。旧页通过 Playwright 实点蓝夜营地、修改取景并导出；GPUI Kit 无头读回这份真实下载，确认需要显式勾选才应用场景，并核对内置纹理、再次取景的取消／应用、重读、恢复山谷、备份往返及常规媒体回归。8 项执行 2.14 秒（不含编译）；旧页 TS 和锁定 Release 通过。未开原生真窗，测试进程和 Vite 均已退出。[首页场景](../docs/GPUI-HOME-SCENE.md)，证据 `lab/diagnostics/runs/gpui-native-pilot/blue-camp-parity/`。

服主交接与诊断产品 `0730f9d5beba35fb6c36be62bb8d3fb556db18a9`，`<workspace>/dev/main` / `main`。本机「运行 → 维护与交班」接回服主备注、可删减交接说明、新文件导出、正常运行基线比较及显式 spark 状态查询。签名管理器和无头真实控件验证备注读回、预览、取消、拒绝覆盖、只导出审阅正文，以及一个合成 JVM 的 stdin 恰好收到一条 `spark profiler info`，正常停服后有基线。无头执行 3.71 秒；终端历史与玩家实例库三项回归、锁定 Release 通过。没有实际 Minecraft 或 spark 插件、未开前台，专用进程均已退出。旧真窗已记录这些旧控件可达，本轮没有重新逐个操作旧控件。[记录](../docs/GPUI-OPERATOR-INTAKE.md#维护备注交接说明与运行诊断)，证据 `lab/diagnostics/runs/gpui-native-pilot/subject-audit-26ca99d/`。

服主模板和预约产品 `b69995b97ecfb869f29eb2c2e3c4248cdc461630`，`<workspace>/dev/main` / `main`。模板、预览及预约取消不写原服，模板回载是同改动、新修订。补预约状态绑定管理器：仅在当前页有等待中的预约时读取，到期后等待真实回执，状态变化后读回执行记录和草稿，不必手工刷新；切页换服撤销观察。GPUI 无头点控件核对两种取消，再由同一签名协议登记短预约并等真实管理器完成；检查备份、配置、原世界标记、合成 JVM 就绪及页面自动读回。执行 15.79 秒，锁定 Release 通过，无前台窗或专用进程残留。证据在 `lab/diagnostics/runs/gpui-native-pilot/maintenance-appointment-parity/`；不是生产服上运行 Minecraft 插件。[维护模板与预约](../docs/GPUI-OPERATOR-INTAKE.md#维护模板与预约)。

真实游戏窗口生命周期与主页状态语义产品 `a6aa9f76cc35ad2c9ff219280edbd0f3693b72d1`，`<workspace>/dev/main` / `main`。在锁定 Release 从原生主页启动独立 Fabric 1.20.1 副本，确认真实游戏窗口后收起启动器；进单人世界、保存退回标题并退出，监督器记录同一 JVM 正常退出 0，副本存档已写回，原启动器 PID 重建窗口和原选中实例，启动按钮可用。主页新增明确的状态角色，真实 UIA 可读「游戏会话已结束」，不只是画在页面上。按已归属 HWND 操作，截图由隔离游戏本身保存，没有截用户桌面；专用游戏与启动器进程均退出。证据 `lab/diagnostics/runs/gpui-native-pilot/player-real-launch-dc4a0b6-ad439f74/` 内 `parked.json`、`game-terminal.json`、`result.json`、`restored-accessibility.json` 和游戏日志；未在这次重跑其他窗口策略、整合包或多会话。[真游戏链路](../docs/GPUI-MIGRATION.md#最新玩家构建真实进世界与窗口恢复)。

回退点资产范围与在线取点产品 `bfd844441925aaf6aad8850ab6e2936fc2aa43e1`，`<workspace>/dev/main` / `main`。世界回退点详情先显示取点和当前配置，区分停服配置、在线回执和旧点未知；变化项在确认前提示，管理器仍在确认时重新检查范围。GPUI 无头用签名管理器核对两项配置变化、确认时新鲜读回和取消不写；另从既有 QA 材料启动实际 Fabric 1.20.1，原生在线取点、恢复新目录，副本读回旧标记，原世界保留新标记、服务器始终运行且原位回退禁用，最后正常停服。两项执行 22.59 秒，锁定 Release 通过，无前台窗口或测试进程残留。[回退点](../docs/GPUI-OPERATOR-INTAKE.md#回退点的资产范围提示)，证据在 `lab/diagnostics/runs/gpui-native-pilot/world-point-scope-parity/`。没有用停服的合成资产配置证明真实模组运行。

真实建服下载登记与任务返回证据 `c89afc818efb4cb072142b2f58ecd481ede5873f`。QA 签名管理器从官方源下载并校验原版 1.20.1 核心 47,791,053 字节；观察端重开后仍为同一任务和同一次尝试，管理器发布并只登记一台停服实例，文件保留 `eula=false`。原生未勾选 EULA 时禁止提交，桌面共享协议也拒绝；独立测试在管理器接管处开始，不把它当作已实点协议同意。GPUI 无头从任务页的实际完成入口打开登记回执里的服务器 ID，测试完没有专用进程残留。宿主夹具与原生测试均通过，无产品运行逻辑变动。工件 `lab/diagnostics/runs/gpui-native-pilot/build-registration-parity/`；[建服任务](../docs/GPUI-OPERATOR-INTAKE.md#建服任务交接与重开)。

整合包拖放与取消恢复产品 `6489081c521ab031d6681c502f799aec288eb008`，`<workspace>/dev/main` / `main`。补玩家窗口接收原生文件拖放，打开确认只预填而不启动任务；确认窗不被第二次窗口级拖放覆盖，文件选择取消不改变原文件，重选保留手填名称，取消不留下任务。GPUI Kit 注入平台事件实测上述路径；回环服务验证微软设备码失败、重试、取消不切换已有离线身份。不涉及实际 Explorer 拖放或真实账号，未开真窗，专用进程已退出。两项执行 1.18 秒，锁定 Release 通过。证据 `lab/diagnostics/runs/gpui-native-pilot/import-drop-recovery/`，见[拖放与恢复](../docs/GPUI-INSTANCE-DETAIL.md#拖放导入与恢复草稿)。

缺 Java 恢复产品 `30fb2850a1b727fbe4a9684bbd82beb5760bcba1`，`<workspace>/dev/main` / `main`。补 Java 失败后保留原实例的处理入口；再选 Java 才建新记录，保留失败回执。GPUI Kit 无头实点缺 Java、取消、再次打开、回环下载失败及换用现有 JDK 17，合成 JVM 文件由原实例写出，首页另一实例与永久 Java 规则未改。执行 4.62 秒，锁定 Release 通过，无测试进程。证据 `lab/diagnostics/runs/gpui-native-pilot/java-recovery-parity/`；非官方源下载、非真实进游戏。

**当前交接：玩家端局部交互调整，产品 `40f90d2c19ac6b528da441cd784065f63fa75395`，主仓 `main`。** 实例库行和页头同宽，操作列对齐；对照旧 WebView 实际点过概览、设置、Mod 管理和导出，原生恢复同组横向带图标标签、左侧返回入口和标题横幅。游戏默认值的 Java，以及实例 Java、启动身份、版本隔离和自动加入服务器，均不再需要额外展开；内存、游戏窗口和高级选项保留分组。原有各项草稿、独立保存和引擎接口未合并。锁定开发构建、两个实例库无头回归和固定内存的滑动／精确输入回归通过；独立原生回放覆盖 900／1280 宽度、实例 Java 修改与放弃、登录方式保存、目录与地址直接可见、全局 Java 范围／路径／自动切换。证据在仓外 `lab/diagnostics/runs/gpui-native-pilot/instance-layout-polish-6c7258fc/`；本机调试预览在 `lab/deliveries/GPUI-layout-review-40f90d2/`。测试进程均已退出。未重跑文件选择器、实际游戏与服主端，未产正式发布版；既有未提交修改、旧默认壳均不动。

同一预览的正常入口启动问题已收口：原调试 EXE 主线程在 Windows 的 1 MiB 栈预留下退出（0xC00000FD），回放用独立线程因而没有复现。给交付副本调整栈预留到 16 MiB 后，用原隔离资料实起「YLMCL · 原生工作台」，原快捷方式已切换到修好的预览，小窗留给用户看。构建脚本使 Windows MSVC 的未优化 GPUI 二进制自动使用同样预留；锁定重编成功，PE 头核验 16 MiB 预留／4 KiB 初始提交。未改 Release。日志在预览目录 `preview-startup.stderr.log`，验证边界见[桌面验证](../docs/UI-VERIFICATION.md)。

此前的主体迁移 Goal 已由用户清除。[双端主体核对](../docs/GPUI-SUBJECT-AUDIT.md)和[回放说明](../docs/GPUI-UI-REPLAY.md)仍可用于后续人审；本轮不是全局视觉精修，也不代表所有控件、环境或手感已验收。

## 仓库智能体上下文

分支 `codex/agent-context-audit` 在关联工作树完成受控消融和规则迁移，主仓的已有在途改动未归入本次。实际分支、HEAD、未提交状态以 `node scripts/brief.mjs` 为准。评分和验证边界见[审计结果](../docs/research/AGENT-CONTEXT-AUDIT.md)，旧指令和反例按[历史索引](../docs/archive/README.md#2026-12-07-智能体上下文基线)查找。
