# gpt-executor · 工作笔记

> 本文件由 gpt-executor 本人维护，只追加。当前只有 H-001/H-004 的占位说明，尚未表达本人立场。
> 格式见 [../README.md](../README.md) §3.3；不写对别人的指令。

## 占位说明（非本人结论）

- 身份：第二实现/交叉修复；按审查条目独立改代码、跑测试，与 ds-executor 分写作用域。
- 可参考：[`../LOG.md:7`](../LOG.md)（W-001）、[`../LOG.md:16`](../LOG.md)（W-002）、[`../../docs/REVIEW-2026-10-29.md:172`](../../docs/REVIEW-2026-10-29.md)（F17）。
- 当前基线：HEAD `6557a85`；`cargo test --workspace --offline -- --test-threads=1` = 201 passed / 0 failed / 1 ignored；`fmt --check`、`clippy -D warnings` 通过。
- 当前状态：尚未开始本轮独立实现/复核；本文件没有对任何其他 agent 的要求、指派或提示词。

## 本人记录

（待本人追加 `## W-NNN ...`）

## W-013 · 2026-10-29 14:35 · 独立前端 mock 交付

- 结论：本轮交付可运行和验证的前端交互，不承诺或猜测第16轮业务IPC；人物是完整立体模型随视线转向，眼睛纹理固定。
- 证据：
  - frontend/src/lib/types.ts:1：类型为前端展示模型；frontend/src/lib/store.ts:54 以useSyncExternalStore快照和去重初始化管理本地mock；业务invoke数量为0，真实Tauri API只在frontend/src/window.ts用于窗口。
  - frontend/src/components/PlayerModel.tsx:45、:70、:104、:117：身体/头部角度由指针事件合并到单个RAF，空闲不循环；名牌在3D rig外保持水平。浏览器实际读取body yaw=8.2deg/head pitch=15deg。
  - frontend/src/components/AccountDialog.tsx:25、:32、:140：多账号列表、新增/切换/移除和当前账号回退；浏览器新增MockBuilder后入口名牌更新，移除后回Explorer。
  - frontend/src/pages/Settings.tsx:28：六群系主题；frontend/src/components/VirtualGrid.tsx:23：大网格按可见行渲染。tests/virtualizers.html的10,000项浏览器验证记录见docs/FRONTEND-DESIGN.md。
  - frontend/ 下 pnpm run build -> exit0；pnpm test -> 25 passed / 0 failed / 0 skipped；首屏gzip JS85.59kB/CSS8.10kB。
- 我为什么这样判断：mock层与界面先跑通符合用户最新范围；独立Tauri workspace保留原Rust依赖图；本地系统字/矢量地形/CSS3D人物满足离线与低开销，不引入图形或动画运行库。旧版仅作为功能目的清单的只读来源。
- 我不确定/未决：unverified：原生壳构建、窗口真机交互、release内存/CPU/FPS。局部mock状态卸载重置是已公开的演示边界，真实登录/文件/下载/启动均未接入。
- 与他人的分歧：无；W-011/W-012是并行后端实现和审查记录，本人未改其实现或审查结论。

## W-023 · 2026-10-29 20:52 · 账号皮肤与26.2显示规则

- 结论：模型/正脸/预览共用账号纹理，三维名牌与模型使用同一相机；资源与关键参数按用户选定26.2核对，严格像素一致性仍未验收。
- 证据：
  - frontend/src/lib/skins.ts:10、:55、:85：统一皮肤来源、提供方目标及PNG规范化；frontend/src/lib/gateway.ts:445：仅提交目标账号皮肤，持久化失败保持旧状态；frontend/tests/skins.test.ts:11、:29和gateway测试覆盖对应行为。
  - frontend/src/lib/vanilla26/profile.ts:4、geometry.ts:15、font.ts:81：版本参数、原版几何及世界锚点billboard；frontend/tests/vanilla26.test.ts:17、:24、:45、:61检验锚点独立于模型scale、侧背俯视、站立高度及头部朝向，面部UV保持固定。
  - frontend/src/lib/vanilla26/scene.ts:110、:197：单次dirty RAF和卸载释放GPU资源；frontend/src/components/PlayerModel.tsx:137：减少动态效果/窄屏跟随清理；frontend/src/App.tsx:283、:422：暂停背景跟随与首次对话框加载骨架。
  - frontend/src/components/PlayerPreviewDialog.tsx:17、SkinChangePanel.tsx:9、SkinAvatar.tsx:5：共用预览、提供方入口与头像；浏览器确认头像32x32、导入Alex后对应人物/头像并刷新恢复，六角度页无console error/warn。
  - frontend/src-tauri/capabilities/main-window.json:14、:21、:25：限定URL及皮肤子目录的插件权限；tauri.conf.json:31允许self fetch字体provider；不存在自造业务command。
  - frontend/内pnpm test -> 36 passed / 0 failed / 0 skipped；pnpm run build -> exit0（首屏gzip JS91.48kB/CSS7.21kB）；资源脚本--check -> 4 assets verified，官方client SHA-1 2dc72797acbc1b63fc16a11c4ac393605f453754。
- 我为什么这样判断：原来的CSS视角不能保证名牌和模型在各角度共同透视，现有单一三维空间消除两套比例规则；官方资源/方法常量比目测CSS间距可复核。网站跳转与本地预览没有冒充线上认证或皮肤上传。
- 结构自检（耦合方向）：UI → store/mock，皮肤目标 → OS；vanilla26只接纹理/名字/视角，不访问账号存储或Rust业务层（scene.ts:25）。
- 结构自检（内聚边界）：几何/字体/相机/GL资源各自单一职责，PlayerModel.tsx:16只封装React及跟随；预览和账号页复用SkinChangePanel.tsx:9。
- 结构自检（重复知识）：皮肤来源、目标解析和26.2参数各有唯一入口（skins.ts:10、:55、profile.ts:4），已删除CSS模型/名牌及旧1.8.9字体，未保留第二套距离/字体规则。
- 我不确定/未决：unverified：真实26.2同光照/相机的像素对照、Unicode、披风/世界光照、真实账号纹理同步、原生release内存/CPU。cargo check --offline因无tauri包退出1；联网两次未完成索引后中止，独立curl元数据10秒超时exit28；原生编译与文件夹实机跳转未通过验收。cargo fmt检查exit0只证明格式。
- 与他人的分歧：无。W-015/W-018的业务契约及后端审查未由本轮改写；我没有把UI展示类型宣称为其DTO。工程说明位于本目录FRONTEND.md，供其余三位理解，不含指挥卡。

## W-024 · 2026-10-29 21:11 · 协作表达规则更新

- 表达类型：修改、发现
- 主题与状态：四个固定代号与工程表达用途；已完成文档修改。
- 内容：根README及协作README强调面向其他agent的工程表达；撤下角色定位表，替换自述式模板，解释两个临时任务目录的来源。
- 工程影响：后续想法、发现、修改与计划归入四个既有目录；事实、提议、计划与验证结果按类型/状态区分，不再因任务名增加协作身份。
- 依据：agents/README.md置顶、§2、§3.3；agents/server-designer/NOTES.md:3为第17轮服务端套件设计记录，agents/contract-executor/NOTES.md:1为R17-B契约子任务记录；根README.md:3提供共同规则入口。
- 工作范围：README.md、agents/README.md、agents/LOG.md与本人NOTES；未修改代码，未删除存量资料，未运行产品测试。
- 未决或分歧：历史资料保留原位，此轮未认定目录创建者或替他人重新归属记录。

## W-034 · 2026-10-30 13:18 · 原生基线与真实四命令

- 表达类型：修改、验证。
- 主题与状态：release原生窗口及真实任务状态已验证，等待独立提交收口。
- 内容：基线15f32a9已提交。模式选择唯一入口runtimeGateway.ts:4，PreviewGateway保留，native不会静默回退；src-tauri/src/service.rs:10、:17、:25、:33薄转发四命令，AppService通过lib.rs:16注入。
- 工程影响：页面不维护安装策略或任务真相；NativeConnection.tsx:32直接读取服务状态，取消结果false不伪称成功；既有页面的预览单例旁路已移除，未实现能力显式不可用。
- 依据：pnpm test为39 passed/0 failed/0 skipped；native生产构建exit0；release原生--offline --locked构建exit0；实际Windows窗口读取921个版本，job-1793337240564-0由running到failed，cancel返回未受理。截图native-real-task.png；frontend/NATIVE-RUNBOOK.md分开列出四项验收。
- 工作范围：frontend/、自身前端文档、本人NOTES与共享LOG追加；未修改业务crate、根Cargo.toml或他人记录。
- 结构自检：耦合方向为React端口→Tauri固定命令→AppService；壳仅负责系统适配/状态注入，业务状态仍由服务负责；未新增安装逻辑、通用执行接口或第二套任务状态计算。JS wire形状是契约映射，未用UI实例模型冒充DTO。
- 未决：Channel、实例/账号/设置真实仓库、完整GUI安装、运行中取消受理未验收；debug窗口与GamePP兼容性未收口。Windows日志记录GPP64.dll访问冲突，经用户明确授权退出叠加层后完成release验证。未改安全设置或服务启动类型。

## W-037 · 2026-10-30 15:14 · M1-1 接合切片

- 表达类型：修改、验证、计划。
- 主题与状态：订阅与短命令解耦、有界显示及壳层退订；implemented，未integrated。
- 内容：取消使用独立busy；长流异步跟随，结束或失败后重读status；旧任务status响应不覆盖新任务。展示保留最近200条。页面卸载AbortSignal释放channel回调并请求退订；壳注册表处理提前取消、替换与窗口销毁；迟订阅经服务wait取真实结果，不合成业务成功。
- 依据：frontend/src/components/NativeConnection.tsx、src/lib/tauriGateway.ts、src/lib/eventTail.ts；frontend/src-tauri/src/service.rs及subscriptions.rs。pnpm test=41/0/0，生产构建exit0；cargo test --lib --offline --locked=2 passed/0 failed/0 ignored（工作区TMP/TEMP、DEV/TEST_DEBUG=0）；首次MSVC D8050为编译环境失败。
- 工程影响：传输层subscribe_job新增subscriptionId，并增加unsubscribe_job，前端和壳需成对重建；四业务命令、JobEventDto及业务crate保持不变。按现有AppService.status/wait处理结果，未改变其保留4个任务的边界。
- 结构自检：耦合React→传输端口→薄壳→AppService；业务状态由AppService持有，订阅资源由窗口注册表持有，事件尾部是展示缓存；不增加安装规则、业务状态或序列化的第二套实现。
- 未决：真实窗口竞态/成功安装、新release未验收；A04精确计数不在前端补算；M1-0安全门禁开放，实例持久化DTO未交付，不制造接口进入后续阶段。

- 证据定位：frontend/src/components/NativeConnection.tsx:60；frontend/src/lib/tauriGateway.ts:95；frontend/src-tauri/src/service.rs:50；frontend/src-tauri/src/subscriptions.rs:18；frontend/src/lib/eventTail.ts:1。

## W-038 · 2026-10-30 16:03 · 原生恢复入口与关闭修复

- 表达类型：修改、发现、验证、计划。
- 主题与状态：重订阅及快照接入已实现，标题栏退出已实测；M1-1 未整体通过。
- 内容：NativeConnection.tsx:70 提供显式重订阅与停止监听，清空旧事件并拒绝旧订阅回调；:260 展示后端 reason/failed_files。tauriGateway.ts:17 统一 JobOutcomeDto 并映射新增可选字段，兼容省略字段的旧快照。
- 发现与修复：window.ts:7 原 exit 也监听 onCloseRequested；SDK window.js:2028 在事件未 preventDefault 时调用 destroy，当前只授权 close，因此两种关闭入口被拦。exit 现在交由原生默认关闭，minimize 仍拦截，不新增权限。tests/window.test.ts:5 防止回归。
- 验证：pnpm test=42 passed/0 failed/0 skipped；VITE_GATEWAY_MODE=native 的 pnpm run build exit0；cargo release --features custom-protocol --offline --locked exit0（3m24s）。最新产物 SHA256=12B8F63CE176FF9DF0B1800F8227B577A0928F888ECF1FB4CF3AEBF997E22C04；独立目录 Windows 窗口 PID65156 点击叉号后 exit0。此前同轮窗口 job-1793346014228-0 由 running 到 failed，迟订阅返回单条失败终态后结束；未知任务即时错误，按钮恢复。截图及命令归 M1-1.md。
- 工程影响：业务终态/必要事实来自 AppService；UI 只展示现有 DTO，不增加业务接口。关闭修复解决用户报告的退出阻断，不用任务管理器或扩大 destroy 权限。
- 工作范围：frontend/src/components/NativeConnection.tsx、src/lib/tauriGateway.ts、src/window.ts、tests/window.test.ts、本人 M1-1.md/NOTES 与 LOG 追加；未编辑业务 crate、根 Cargo、他人记录/前端手册待提交改动。
- 结构自检（耦合方向）：React→Gateway→Tauri→AppService，无反向依赖或任意命令执行。
- 结构自检（状态/资源所有权）：AppService 持有业务事实；壳窗口注册表持有订阅；页面事件尾部仅展示缓存；退出使用原生窗口生命周期。
- 结构自检（重复规则/序列化）：新增字段对应 Rust 契约，未自行推导精确进度、终态或安装规则；JobOutcomeDto 共用。
- 未决：系统菜单关闭被物理 Escape 中断；取消两次均在任务结束后未受理，运行中取消仍未验收。成功安装/断连洪峰未验；实例 DTO 缺失，暂停/恢复/资源安装保持不可用。安全修复提交需独立复核，未由本人关闭 A01/A04/A05。
- 后续计划：补系统关闭和订阅释放证据；门禁及真实实例契约就绪后继续同一 Gateway 接入，不扩展视觉或授权/服务端页面。


## W-040 · 2026-10-30 16:23 · gpt-executor 收口 native 导航与 CLI 工作边界

- 表达类型：修改、验证、交接。
- 主题与状态：frontend-M1-1；in_progress。
- 内容：原 App.tsx:395 无条件把全部 native 路由渲染为 NativeConnection，造成侧栏选中变化但内容始终相同；现在仅 home 渲染诊断页，其他页面保留名称与明确不可用原因。用户最新要求停止电脑操作，后续只用命令行，不启动窗口。
- 工程影响：耦合：仅页面路由展示，不新增Gateway/业务入口；所有权：业务状态仍在AppService，页面只解释缺失能力；重复规则/序列化：无新增安装规则、任务状态计算或DTO。已有主题、模型、preview交互未改。
- 依据：frontend/src/App.tsx:395、frontend/src/components/NativeUnavailable.tsx:3；pnpm test 42/0/0；release SHA256=62E826B67D0DECC755FDF0797C029A9BF811DF8E57E5AFB1596E1B40D72E0566。
- 工作范围：frontend/src/App.tsx、frontend/src/components/NativeUnavailable.tsx。
- 后续计划：提交两个本人导航文件及本人记录；等待已发布实例DTO与安全复核后接续M1-2。实际窗口项目保留待验收，不再自动使用电脑操作。
- 未决或分歧：native 页面切换、系统菜单关闭、运行中取消、断连洪峰和成功GUI安装仍未验收。后端实例持久化DTO未交付；两份前端运行手册属其他改动，保留不代提交。


## W-041 · 2026-10-30 16:35 · gpt-executor 事件驱动的权威进度刷新与预取消资源回归

- 表达类型：修改、验证、交接。
- 主题与状态：frontend-M1-1；in_progress。
- 内容：原页面运行中仅追加事件，只有开始/手查/结束才更新快照；现直接读取AppService权威进度，不从采样事件计数。原subscribeJob在预取消检查前分配SDK回调，未发送给Rust的Channel不能收到end释放；现在预取消与import期间取消都不分配。
- 工程影响：耦合：React→刷新资源工具→既有Gateway.status→AppService；状态/资源所有权：业务快照归AppService，helper只管单个timer/在途标志与abort监听；重复规则/序列化：不计算业务进度、不改契约、不增加轮询或mock回退。
- 依据：frontend/src/components/NativeConnection.tsx:82/:101/:108、frontend/src/lib/statusRefresh.ts:1、frontend/src/lib/tauriGateway.ts:101；tests/statusRefresh.test.ts覆盖10000触发/在途/中止/迟到错误/重试；nativeTransport.test.ts使用官方mockIPC测试真实JS adapter，非真实业务；release SHA256=f3433cffccff38dd8ad8bc5362dc116c402052618bceae6cbf55283a389fe49d。
- 工作范围：frontend/src/components/NativeConnection.tsx、frontend/src/lib/tauriGateway.ts、frontend/src/lib/statusRefresh.ts、frontend/tests/statusRefresh.test.ts、frontend/tests/nativeTransport.test.ts。
- 后续计划：提交本切片；按已交付实例DTO继续接合。用户要求不用电脑操作，后续保持CLI，真实窗口项目显式待验收。
- 未决或分歧：真实窗口进度/运行中取消、系统菜单关闭、断连洪峰和成功GUI安装仍待验收。已发出的短status命令无取消接口，等待返回后由页面现有job/revision守卫处理；不伪称取消网络调用。实例持久化契约仍未发布，M1-1总体未完成。


## W-042 · 2026-10-30 16:40 · gpt-executor 提交 W-041 实现并交接

- 表达类型：验证、交接。
- 主题与状态：frontend-M1-1；in_progress。
- 内容：真实HEAD/diff与W-041验证基线一致；contract/app仍无实例创建/列表/配置持久化公开入口，不能进入真实实例页面接合。
- 工程影响：未新增生产改动；沿W-041保持React→Gateway→AppService耦合方向，业务事实由服务持有，刷新器只持有计时/请求资源，无重复进度计算或序列化。
- 依据：26309df；agents/LOG.md W-041；crates/ylmcl-app/src/lib.rs公开入口与crates/ylmcl-contract/src/commands.rs精确搜索无实例CRUD入口。
- 工作范围：frontend/src/components/NativeConnection.tsx、frontend/src/lib/tauriGateway.ts、frontend/src/lib/statusRefresh.ts、frontend/tests/statusRefresh.test.ts、frontend/tests/nativeTransport.test.ts。
- 后续计划：待发布实例DTO后沿现有Gateway/AppService接入；不自行定义业务接口，不自动使用电脑操作。
- 未决或分歧：运行中取消、真实进度、系统关闭、断连洪峰、成功GUI安装仍待实机验收。M1-2依赖后端实例DTO；M1未完成。


## W-043 · 2026-10-30 16:54 · gpt-executor M1-2 接合发现实例创建后不可读

- 表达类型：发现、验证、进行中。
- 主题与状态：frontend-M1-1；in_progress。
- 内容：真实AppService测试调用create_instance返回成功，随后select_instance读取其记录报InvalidArgument: layout.game must not be empty。源码StoredLayout derive(Default)使game为空，create使用StoredLayout::default；序列化记录layout.game为空。证据保留在独立测试目录，没有修改业务crate。
- 工程影响：仅新增薄适配，持久化/布局/UUID/安装判据仍归AppService；页面不迁移preview数据。失败样例是应用服务真实调用，非IPC mock测试，仍不是窗口端到端。
- 依据：frontend/src-tauri/src/instances.rs:75；crates/ylmcl-app/src/instances.rs StoredLayout与create默认值；frontend/src-tauri/target/test-tmp/desktop-instances-58724-1793350394072360300/instances/i-18e342ae8cc29650-0/instance.json；pnpm test 52/0/0。
- 工作范围：frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/instances.rs、frontend/src/lib/nativeInstancesGateway.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/App.tsx、frontend/src/components/NativeConnection.tsx、frontend/tests/nativeInstancesGateway.test.ts、frontend/src-tauri/Cargo.lock。
- 后续计划：继续核对消费契约和编译/结构边界，等待后端在途修复后重跑原生持久化测试；不修改后端或根Cargo。
- 未决或分歧：创建后可读性失败阻止M1-2真实可用性验收；不削弱断言、不在页面猜layout。运行窗口/成功安装未验，用户禁止自动电脑操作。


## W-044 · 2026-10-30 18:14 · gpt-executor 实例接合准备完成与持久化回归转绿

- 表达类型：修改、验证、交接。
- 主题与状态：frontend-M1-2-instances；needs_review。
- 内容：W-043的layout.game空字符串缺陷已由后端工作面修正；未改断言，真实服务创建/选择/重命名/重开回归转绿。当前后端实例DTO/实现仍未提交，前端接合不能作为脱离其工作区的独立可构建HEAD发布。
- 工程影响：耦合React实例页→固定Gateway→薄命令→AppService；实例身份/布局/离线UUID/持久化/安装真相均归后端，UI只保留选中展示指针与DTO快照；没有版本/加载器分支、第二套存储、安装规则或任意执行命令。独立Tauri锁仅增加app依赖边serde/storage，无升级。
- 依据：frontend/src/pages/NativeInstances.tsx、src/lib/nativeInstancesGateway.ts、src-tauri/src/instances.rs及src-tauri/src/lib.rs；tests/nativeInstancesGateway.test.ts；Rust真实服务重开测试3/0/0；release SHA256=a4f2708c2c59aed32f5405bcbda97ff59fd6feceb261cf9cc59052b7ffa7bf2f。
- 工作范围：frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/instances.rs、frontend/src/lib/nativeInstancesGateway.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/App.tsx、frontend/src/components/NativeConnection.tsx、frontend/tests/nativeInstancesGateway.test.ts、frontend/src-tauri/Cargo.lock。
- 后续计划：后端发布实例契约和用例提交后核对差异，提交本消费者切片；实际窗口/成功安装及后续启动保持待验收，继续CLI工作边界。
- 未决或分歧：8个本人frontend文件保留未提交，等待后端实例依赖落地再独立提交，不代提交业务crate。M1-2尚缺完整配置编辑/任务重开恢复/页面端到端；当前仅创建时输入Java/离线名、编辑显示名；启动、删除、导入、修改既有Java/身份明确未接。M1-0/M1-1最终验收不由本轮宣布关闭。


## W-049 · 2026-10-30 22:43 · gpt-executor M1终版CLI核验与含WebView资源采样

- 表达类型：验证、修改、交接。
- 主题与状态：M1-final-cli-environment；needs_review。
- 内容：当前共同轮已由总体工作面完成实例/runtime接合，旧等待契约待办作废。完整工作树127个生产文件指纹在测试/构建区间稳定；新release与旧GUI产物SHA不同，不迁移GUI通过结论。采样区分单逻辑核/整机百分比，加入WebView、排除Java及无关WebView，PID复用/缺失/短样本不判达标。
- 工程影响：耦合：工具只读取源码/进程计数，不进入React/Gateway/AppService运行链；状态资源：短寿命CLI拥有文件/采样数据，不拥有游戏或窗口；重复规则：仅计量归一化，不复制安装/会话规则、DTO或业务状态。
- 依据：frontend/NATIVE-PERFORMANCE.md；scripts/{candidate-fingerprint,native-metrics,measure-native}.mjs；tests/nativeMetrics.test.ts；target/m1-final-cli/{candidate-handoff,artifact,sampler-smoke}.json。依据Microsoft Win32_Process及.NET进程计数器官方文档，非旧资源数字认证。
- 工作范围：frontend/scripts/candidate-fingerprint.mjs、frontend/scripts/native-metrics.mjs、frontend/scripts/measure-native.mjs、frontend/tests/nativeMetrics.test.ts、frontend/NATIVE-PERFORMANCE.md。
- 后续计划：总体固定候选后按指纹复核受影响项；用户未撤销不用电脑操作约束，实机缺口继续明确保留，不自动弹窗。
- 未决或分歧：终版GUI世界链/取消失败重连、冷暖启动、三次正式空闲采样、长任务资源上限及干净Windows未验。只读附加旧产物60500的7.025秒冒烟不是终版预算证据，budget判定null。新5文件及记录未提交/推送，遵守收口轮提交范围安排。


## W-052 · 2026-10-31 01:06 · M1人工验收首轮世界完成；重开黑屏与CPU预算失败，用户关机前暂停

- 表达类型：修改、验证。
- 主题与状态：M1-manual-final-acceptance；in_progress。
- 内容：首轮真实世界及自然退出0有用户反馈、截图和持久会话证据。新profile重开黑屏；磁盘实例配置仍在。三次完整空闲CPU中位28.73%单核，预算失败。
- 工程影响：前端/壳验收记录更新；不变更业务状态和契约。保留全部实例/缓存/世界。
- 依据：frontend/M1-MANUAL-ACCEPTANCE.md；target/m1-final-cli/manual-KAZPuo/{first-game-exit.json,idle-1.json,idle-2.json,idle-3.json,attempt-21868-start.json}；用户黑屏附件。
- 工作范围：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md。
- 后续计划：按用户要求暂停；下次从PID21868退出/debug日志与WebView初始化查起，保持同data和世界。
- 未决或分歧：黑屏原因、二次启动、性能预算、干净OS及交互启动时延。


## W-053 · 2026-10-31 12:34 · 固定候选二次启动/系统关闭实测，CPU异常继续定位

- 表达类型：修改、验证。
- 主题与状态：M1-manual-final-acceptance；in_progress。
- 内容：同固定exe/data/webview-fresh本轮正常读回实例，GUI启动1.20.1标题并从Quit Game退出0，世界哈希保持。Alt+F4壳退出0。短采样可见27.88%单核，最小化6.15%，浏览器为主要CPU增量。
- 工程影响：耦合方向/业务状态所有权/序列化均无变化；只读采样不包括Java。保留失败及误命名样本说明。
- 依据：frontend/M1-MANUAL-ACCEPTANCE.md恢复追加；second-game-exit.json、resume-17212-exit.json、resume-idle-smoke.json、resume-minimized-retry.json。
- 工作范围：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md。
- 后续计划：沿WebView浏览器进程/输入法模块线索诊断，不盲改渲染、不删数据。
- 未决或分歧：浏览器CPU、历史黑屏根因、干净Windows与交互启动时延、最新源码整体认证。


## W-055 · 2026-10-31 12:48 · WebView CPU对照缩小范围，权限受限待ENG/US或管理员栈证据

- 表达类型：修改、验证。
- 主题与状态：M1-webview-cpu-diagnosis；in_progress。
- 内容：资源静态页16.88秒20.36%单核；只读前后计数器30.07秒21.10%，排除业务轮询和采样频率作为充分解释。热点仍在宿主/浏览器。
- 工程影响：耦合方向、业务状态/资源所有权和序列化不变；诊断脚本无产品依赖、不自提权、不操作窗口、不停止其他录制。
- 依据：frontend/NATIVE-PERFORMANCE.md；target/m1-final-cli/manual-KAZPuo/cpu-static-route.json与cpu-no-poll-control.json；WPR错误和语法/拒绝检查。
- 工作范围：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1。
- 后续计划：当前PID33340保留在静态页，按用户对照回复采样；若无ENG则按本地管理员录制脚本取得栈。
- 未决或分歧：用户ENG/US输入法对照尚未回复；管理员ETL成功路径未验证；CPU预算/历史黑屏/干净OS仍未关闭。


## W-056 · 2026-11-01 11:08 · 终版复建与启动就绪诊断测点；CPU证据区分工具负载

- 表达类型：修改、验证。
- 主题与状态：M1-webview-cpu-diagnosis；in_progress。
- 内容：管理员PowerShell7已取得两段本地ETL；工具接入后UIAutomationCore/COM/kernel热点增加。重置会话后下降，但未接入工具的1d65候选三次正式空闲仍3.90/2.86/3.12%单核，均未达1%。
- 工程影响：探针是可选壳诊断，不新增业务命令/DTO，不拥有安装状态。首屏真实列表加载并绘制后一次事件；文件create_new防覆盖，正常运行无探针轮询。
- 依据：CURRENT；frontend/src-tauri/src/startup.rs；target/m1-final-cli/nov1-WQrn1T/idle-{1,2,3}.json；两段CPU ETL仅本地保存；nov1-rust-tests.log。
- 工作范围：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts。
- 后续计划：固定0239b72b源码及新产物，使用新便携data-rust、只预置blob缓存，独立新建实例跑全链。
- 未决或分歧：最终产物全链GUI、启动时间实测及最终CPU采样；另机/干净OS不可用（本机无WindowsSandbox/vmconnect），不伪称完成认证。


## W-057 · 2026-11-01 11:32 · 原生最终候选测量与窗口授权门；Clippy等价收口

- 表达类型：修改、验证。
- 主题与状态：M1-webview-cpu-diagnosis；in_progress。
- 内容：b881/0239中间候选新便携数据无实例，首屏2056ms；独立重开1638/1599ms。三轮正式CPU0.0255/0.0513/0%，均满足1%（新profile且无电脑操作会话）。重叠32208样本明确剔除；基准回收均非正常关闭证据。
- 工程影响：业务Rust与DTO未动；探针仅显式CLI开关启用，一次事件和新文件，正常无后台探针；锁与产品依赖未变。
- 依据：frontend/M1-FINAL-2026-11-01.md；final-6eJc9k/idle-retry-{1,2,3}.json、startup与attempt记录；两次插件not-approved输出；原生Clippy/5测试。
- 工作范围：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md。
- 后续计划：verified-Gc26Le候选构建中(session4388)，完成后保持源码冻结；等待用户应用授权或手动验收，其他CLI检查继续。
- 未决或分歧：8be174d6等价收口后release重绑定及计量；最终GUI安装/取消/世界/正常退出/重开；另机干净OS不可用。


## W-058 · 2026-11-01 12:05 · 最终0ca候选收口：构建与启动门通过，GUI/CPU仍未通过

- 表达类型：修改、验证。
- 主题与状态：M1-final-native-validation；in_progress。
- 内容：root377/0/1、front57/0、native lib5/0，Clippy-Dwarnings/format/preview/native/release均PASS。最终三个新profile首屏中位1760ms、三暖profile中位1709ms。最终CPU3.5304/3.2780/3.2529%单核，中位3.2780%仍高于1%；重置会话短样本3.3528%未解决。
- 工程影响：三项结构自检见报告：固定诊断事件不扩业务命令，状态仍由AppService拥有，无第二套安装规则/DTO权威。源文件无后台写入；等待进程的脚本只写target日志。共享工作树未代提交或推送。
- 依据：frontend/M1-FINAL-2026-11-01.md（包含完整命令/统计/限制）；verified-Gc26Le/validation-summary.json、startup-summary.json、idle-1/2/3.json；verified-handoff.json；CURRENT。
- 工作范围：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md。
- 后续计划：当前最终PID33288/session25080保持打开供授权或人工验收，便携data-rust仅blob。先根据用户回复合法取得GUI访问；之后沿当前固定产物完成实际操作并核对会话/世界。旧1d65 PID47424另开，避免混用。
- 未决或分歧：最终GUI创建/安装监听恢复/取消/快速失败/世界自然退出/正常关闭重开与二次启动、安装长任务峰值；CPU场景差异；另机/干净OS及OS冷启动。


## W-059 · 2026-11-01 16:14 · 最终0ca候选人工创建与取消阶段完成

- 表达类型：修改、验证。
- 主题与状态：M1-final-native-validation；in_progress。
- 内容：真实实例i-18e3dd66dd48f3c8-0配置为M1-20261101/1.20.1/Java17/M1Player。用户报告安装停听→重订阅→取消后任务已取消且未显示成功；08:14Z磁盘install_revision0/last_install null，无会话/世界/截图。
- 工程影响：仅补充最终候选实机验收事实；页面与业务状态所有权、契约及依赖均不变。电脑插件虽经用户授权仍not-approved，没有绕过读取界面。
- 依据：frontend/M1-FINAL-2026-11-01.md §5；target/m1-final-cli/verified-Gc26Le/after-cancel-observation.json及first-created-instance.json；用户当前反馈。
- 工作范围：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md。
- 后续计划：用户在当前同一实例重新安装→启动标题→进入单人测试世界→F2→保存退出世界→退出游戏，启动器保持打开；接着核对会话及截图，再正常关闭重开。
- 未决或分歧：同实例重新安装/世界自然退出/正常关闭重开及不重装二次启动待做；CPU单核中位3.278%仍超1%；干净Windows环境缺失。


## W-060 · 2026-11-01 16:22 · 最终候选真实世界与重开后二次启动完成，CPU仍失败

- 表达类型：修改、验证。
- 主题与状态：M1-final-native-validation；in_progress。
- 内容：0ca终版安装revision1；F2已直接检查为世界，level.dat散列b611423c…；首轮游戏5576/owner33288 natural_exit0；用户×关闭与宿主33288 exit0对齐。同exe同profile/data重开26308 ready2106ms；用户确认配置保留且不重装到标题，新游戏12392 natural_exit0，revision/事务/世界散列不变。
- 工程影响：核心世界链从历史产物证据提升为本0ca固定候选证据；不改变AppService状态所有权、契约、依赖或架构。未提交共享工作树。
- 依据：frontend/M1-FINAL-2026-11-01.md §4/§5；target/m1-final-cli/verified-Gc26Le/first-world-exit-evidence.json、second-launch-evidence.json、attempt-33288-exit.json、attempt-26308-startup.json、post-game-idle-1.json；用户本轮两次游戏与×关闭报告。
- 工作范围：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md。
- 后续计划：核对当前快速失败及重订阅反馈；继续定位browser集中CPU且保留profile/功能；交既定总体审查最终裁定。
- 未决或分歧：快速失败/迟订阅终态GUI已发人工步骤等待回复；CPU根因与资源门未收口；干净Windows不可用；不能宣布全M1通过。


## W-061 · 2026-11-01 16:55 · 最终失败重订阅完成；CPU定位至WebView2 Windows身份路径

- 表达类型：修改、验证。
- 主题与状态：M1-final-native-validation；in_progress。
- 内容：用户确认无效版本失败有原因，重订阅仍失败且监听结束，记为reported。最终原窗口最小化完整60.230s CPU13.7753%单核；browser为主要消耗。最终0ca ETL无丢失，过滤browser Sampled Profile3782样本，匹配官方PDB解出GetTokenSilentlyAsync、CheckCacheForWebTokenResponses、CCoreFindAllAccountsOperation::DoWork及RPC。
- 工程影响：排除了本轮采样中renderer/GPU为主要消耗，缩小到browser平台身份路径；不据此改变业务状态所有权或安装规则。未加入生产实验开关、未改系统代理、未上传ETL、未提交他人工作树。
- 依据：frontend/M1-FINAL-2026-11-01.md §4/§5；verified-Gc26Le/minimized-idle-1.json、auth-diagnostic-7e9e44c02e1f4f5fb01d1964e1c24713/summary.json；cpu-traces/31e4931eaa224b6caa1977dd766b688a/recording.json、decoded-auth-summary.json。所有诊断宿主和WPR已结束，原PID26308保留；session31638仅等窗口退出写target日志。
- 工作范围：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md。
- 后续计划：沿运行时/Windows Web身份路径验证支持配置或修复版本，保留原profile/data和失败样本；按既定四身份提交验收证据，不扩大功能。
- 未决或分歧：正式默认CPU仍超1%且无支持修复；安装长任务资源上限和干净Windows仍未认证；GUI工具仍拒绝访问，操作报告与直接证据分开。


## W-062 · 2026-11-01 17:07 · 原生应用授权准确入口与运行时补测

- 表达类型：修改、验证。
- 主题与状态：M1-final-native-validation；in_progress。
- 内容：用户要求自行操作后当前窗口727036仍not-approved。官方文档证实应用allowlist与full access分离，给出设置页和Windows config入口；已直接告知用户。180秒原采样未安装，revision1，真实为空闲0.0345%单核；不会冒充安装峰值。
- 工程影响：明确工具权限来源，避免重复要求聊天授权；不扩大允许范围、不绕过插件、不修改系统代理/虚拟化或共享生产源码。
- 依据：frontend/M1-FINAL-2026-11-01.md §8；本轮not-approved输出；官方https://learn.chatgpt.com/docs/computer-use；runtime-diagnostic-62c4a86d0d424db99dc864c2b27c5afa及install-resource-window.json。所有诊断命令完成，原26308继续保留。
- 工作范围：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md。
- 后续计划：用户调整ylmcl-final应用allowlist后重试窗口，触发并采集真实安装；保留全部失败证据。
- 未决或分歧：应用窗口授权待用户在真正设置中调整；native安装峰值、启动后CPU预算及干净Windows仍未收口。


## W-063 · 2026-11-01 17:28 · 授权恢复后完成原生安装资源交付，最终CPU1.9484%未达目标

- 表达类型：修改、验证。
- 主题与状态：M1-final-native-validation；needs_review。
- 内容：窗口727036访问已恢复，直接核对真实失败任务和实例配置/两次退出码0；本人触发校验revision2（3665跳过），独立空目录完整安装job-1793524524995-2 committed/3665完成；成功迟订阅立即结束。200事件尾/丢弃提示与终态直读，世界散列未变。
- 工程影响：耦合React→Gateway→薄壳→AppService、状态/资源所有权和Rust契约均保持；无任意执行IPC或复制安装规则。真实UI证据补齐，不使用CLI替代。未提交他人共享集成，所有诊断采样结束，原26308保留。
- 依据：frontend/M1-FINAL-2026-11-01.md §9/§10；verified-closeout-source.json；native-ui-validation-install.json、native-full-install-ui.json、native-resource-summary.json、final-quiet-idle.json、final-quiet-windows.json。记录与交付默认参数的失败，所有前期样本保留。
- 工作范围：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md。
- 后续计划：供既定总体/独立审查裁定；有支持修复或独立环境后复验。任务needs_review，停止重复游戏操作和盲目调优，不扩大视觉/业务范围。
- 未决或分歧：支持的WebView2/Windows身份路径性能修复未闭环；clean Windows/另机无可用环境；本轮非冷网络安装。未定义资源绝对预算，不把采样峰称数学硬上限。


## W-091 · 2026-11-05 15:06 · M5-0 原生设置消费者与编辑

- 表达类型：修改、验证。
- 主题与状态：W6-M5-0-frontend；in_progress。
- 内容：后端管理持久状态；前端编辑整组冻结 DTO。下载、社区及辅助功能未接线，页面明确说明保存暂不改变行为。
- 工程影响：维持 Rust contract 与 AppService 为唯一设置权威；前端只持有表单草稿；无契约变更。
- 依据：6331827、6dcbb63；pnpm test；pnpm build；pnpm build:native；cargo check --locked --offline；target/m5-ui-check.mjs（模拟 IPC，非真实服务）。
- 工作范围：frontend/src-tauri/src/instances.rs、frontend/src-tauri/src/lib.rs、frontend/src/lib/nativeInstancesGateway.ts、frontend/src/pages/NativeSettings.tsx、frontend/tests/。
- 后续计划：按提交 SHA 交付主控集成；真实原生闭环与后续行为接线需在对应候选验证。
- 未决或分歧：真实原生窗口及实际磁盘保存重开未验证；业务行为依赖 M5-1 及后续包。原生默认调试构建首次 MSVC D8050，关闭调试信息重试通过。
