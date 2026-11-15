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


## W-079 · 2026-11-03 00:06 · 接替中断gpt-executor，冻结界面并重建M2账号接合盘面

- 表达类型：修改、验证。
- 主题与状态：M2-native-account-handoff-recovery；in_progress。
- 内容：原CURRENT106/session空但混有已撤销视觉成果与过期hash，NOTES最后M1 W063。H027已回退到原视觉并保留认证接点。现行HEAD288f120，账号Gateway/store/observer/startController、账号组件、Tauri七命令及launch account_id接合仍在，部分未跟踪。
- 工程影响：恢复正确任务和证据入口，保持React→Gateway→薄壳→AppService与Rust认证/凭据权威，不重启撤销视觉、不重复后端实施。不清理回退备份或--help数据目录，不提交共享改动。
- 依据：agents/README.md H027；git diff -- frontend；frontend/docs/2026-11-03-m2-handoff.md；本轮前端73/0和原生7/0及native前端构建结果。
- 工作范围：frontend/docs/。
- 后续计划：在不改界面前提下重建同版原生release，验证账号开始/取消/关闭；真人授权由用户本人完成。
- 未决或分歧：当前回退界面版原生release/GUI接合、真实授权、正版启动/刷新重开/在线验证待验；M1 CPU/干净Windows发布门保留。


## W-080 · 2026-11-03 11:55 · 收口 M2 原生账号竞态、构建与验收交接

- 表达类型：修改、验证、审查修复、交接。
- 主题与状态：M2-native-account-handoff-recovery；implemented。
- 内容：独立复核无Critical、两项Important：取消后旧轮询覆盖终态、失败重试误显示离线。均有RED→GREEN测试。最终release已生成；旧探针首屏后栈溢出，Windows首故障模块为第三方GamePPSDK GPP64.dll，不能据此验收GUI。
- 工程影响：仅前端账号语义与竞态修复及测试/交接文档；不恢复撤销视觉，不改业务Rust，不引入第二认证状态机，不混用preview/native。
- 依据：frontend/docs/2026-11-03-m2-handoff.md；独立复核agent-2；node scripts/check.mjs --scope frontend；Tauri locked/offline测试；cargo test -p ylmcl-app --test auth_flow；pnpm native:build；target/m2-native-current-1793676518/。
- 工作范围：frontend/src/components/NativeRuntime.tsx、frontend/src/components/NativeAccountControls.tsx、frontend/src/components/NativeAccountDialog.tsx、frontend/src/lib/authAttemptObserver.ts、frontend/tests/authAttemptObserver.test.ts、frontend/tests/nativeRuntimeAccounts.test.ts、frontend/docs/。
- 后续计划：gpt-reviewer/ds-reviewer继续做独立质量与集成裁定；在无第三方注入干扰的环境做同版GUI，用户本人完成真实授权后分步验收。
- 未决或分歧：当前环境的原生GUI账号开始/取消/关闭未验；真实Microsoft授权、正版启动、刷新、移除后拒绝、在线会话、进入世界均未验；M1 CPU/干净Windows发布门未关闭；后端其余事项按owner推进。


## W-091 · 2026-11-03 19:53 · W0 前端 R2 原生启动与空闲基线

- 表达类型：修改、验证。
- 主题与状态：M3-W0-R2-native-performance-baseline；implemented。
- 内容：候选 HEAD 7d91b66 加共享工作树，构建前后 production_sha256 均为 b72e61f6…（142 文件），exe 739a9f6e…。暂存正常目录后启动中位：新 profile 1217ms、暖启动 1143ms、三次独立 1010ms；空闲 CPU 同进程连续中位 0.1779%、三次独立中位 0.2805%，六次均 ≤1% 单核，unmatched/disappeared=0。工作区 exe RID 4096，直启 6 次首屏前 exit -1073741819 且无 metrics；相同字节运行时 RID 8192，GamePP 9 进程保持运行。
- 工程影响：仅前端性能测量与证据文档；React→Gateway→薄壳→AppService、契约与状态所有权未变。正常目录暂存产物仍是本机原生验收路径，工作区 Low 失败不能替代或推翻该路径。
- 依据：frontend/NATIVE-PERFORMANCE.md §2026-11-03 M3 W0 R2；frontend/test-results/r2-baseline/20261103T110913Z/ 的 candidate-{before,after}.json、startup-*.json、cpu-*.json、rounds-summary.json、idle-summary.json、staged-artifact.json、environment.json、startup-summary-workspace-low.json；cargo build --manifest-path frontend/src-tauri/Cargo.toml --release --features custom-protocol --offline --locked exit0。
- 工作范围：frontend/scripts/、frontend/test-results/、frontend/NATIVE-PERFORMANCE.md。
- 后续计划：在受控负载与 OS 冷缓存口径下复测并补账号/安装/游戏后长时样本；M3-0 已由 ds-executor 冻结，后续可按已冻结 DTO 梳理 M3 最小展示改动。
- 未决或分歧：R2 门仍缺 OS 冷缓存口径、受控负载、账号/安装/游戏后长时资源、干净 Windows/第二用户与截图/交互证据；本轮未复现黑屏，也未建立黑屏修复结论。pwsh 未安装，暂存用等价 PowerShell 5.1 检查。


## W-093 · 2026-11-03 20:04 · W0 前端展示差距：已冻结 DTO 与最小改动

- 表达类型：发现、计划。
- 主题与状态：M3-W0-frontend-preparation；implemented。
- 内容：InstanceSummary 已带 source(kind/id/adapter/note)、components(id/version/source)、java(path/major)、installed/install_revision 与 issues；原生页面已展示列表组件、详情来源/Java/修订、创建/安装/运行与错误。缺口：详情缺 components 区与 source.adapter/note；CreateInstanceRequest 无 loader、StartInstallRequest 无 loader/source；支持矩阵只在 fixtures/m3，InstanceSummary 无 required Java/support 状态；R4 读侧迁移仍未关闭。
- 工程影响：明确前端继续只消费 Gateway/DTO，不新增版本或 loader 专属页面，也不把 preview mock 当业务真相；M3-4 的展示顺序与阻塞项有了可执行清单。
- 依据：frontend/docs/2026-11-03-m3-w0-display-gap.md；crates/ylmcl-contract/src/instances.rs:61-193；frontend/src/lib/nativeInstancesGateway.ts:18-137；frontend/src/pages/NativeInstances.tsx:188-353；frontend/src/components/NativeRuntime.tsx:29-166；fixtures/m3/support-matrix.json:6-81；W-089/W-090/W-092 的安装/启动与 R4 缺口；frontend/NATIVE-PERFORMANCE.md §2026-03 R2 基线。
- 工作范围：frontend/scripts/、frontend/test-results/、frontend/NATIVE-PERFORMANCE.md、frontend/docs/。
- 后续计划：先做详情 components 与 source.adapter/note 的纯展示；随后按 contract 冻结结果接创建/安装选择与支持状态；M3-4 前等后端关闭读侧迁移。
- 未决或分歧：纯展示改动尚未实施；loader/source 与支持状态契约未冻结；R4 读侧迁移与 M3-4 联调未做；R2 门仍缺受控负载、OS 冷缓存、干净 Windows/第二用户与交互证据。


## W-094 · 2026-11-03 20:12 · W1 前端统一组件/Java 展示（不新增契约）

- 表达类型：修改、验证。
- 主题与状态：M3-W1-frontend-unified-display；implemented。
- 内容：详情区现在展示 components（id/version/source）、source.kind/id/adapter/note 与 java.path/major；major 缺失时显示“主版本未观测”，java 缺失显示“未指定”，不从版本名推断 loader。新增 3 条单测覆盖来源可选字段、vanilla game 与 Fabric loader 组件形状、未知 major。前端全量 82 passed / 0 failed；tsc -b、native 与 preview 构建 exit0。
- 工程影响：展示格式化集中到 instanceDisplay 单点，页面只消费 Gateway/DTO；没有第二份业务真相，也没有按版本/loader 分叉的页面规则；布局、主题与视觉未改。
- 依据：frontend/src/lib/instanceDisplay.ts；frontend/tests/instanceDisplay.test.ts；frontend/src/pages/NativeInstances.tsx:242-248；frontend/docs/2026-11-03-m3-w0-display-gap.md §7；node_modules/tsx/dist/cli.mjs --test 全量 82/0；tsc -b TSC_OK；vite build --mode native / vite build exit0。
- 工作范围：frontend/src/pages/NativeInstances.tsx、frontend/src/lib/instanceDisplay.ts、frontend/tests/instanceDisplay.test.ts、frontend/docs/。
- 后续计划：等 contract 冻结后接创建/安装选择与支持状态；M3-4 前等后端关闭读侧迁移；真实展示回归留给 M3-4 或用户授权 GUI。
- 未决或分歧：loader/source 与 required Java/support 状态需 contract/AppService 先冻结；R4 读侧迁移未关闭；真实窗口/截图/交互未验；R2 门仍未关闭。


## W-095 · 2026-11-03 20:26 · W2 可做部分：M3-4 结构门核查与 R3 清单

- 表达类型：发现、验证、修改。
- 主题与状态：M3-W2-frontend-structural-audit-and-r3-prep；implemented。
- 内容：原生模式只接 home/instances/downloads，其余路由显式不可用；Native 页面/网关未出现版本名或 loader 分支；localStorage 只在 preview gateway；实例页刷新重读 Gateway 快照并展示 issues。发现 Java 不可用页文案与实例 Java 配置能力矛盾，已改为准确表述。前端全量 82 passed / 0 failed；tsc、native 与 preview 构建 exit0。
- 工程影响：前端结构门有可复核证据，Java 页面不再对用户陈述错误能力；R3 的执行条件、步骤和证据口径固定，避免把新数据目录或单次成功当干净环境通过。
- 依据：frontend/docs/2026-11-03-m3-w0-display-gap.md §8；frontend/docs/2026-11-03-r3-clean-windows-checklist.md；frontend/src/components/NativeUnavailable.tsx:8；frontend/src/App.tsx:402-421；frontend/src/lib/gateway.ts:19,280-285；NativeInstances.tsx:41-81,200-224；tsx 全量 82/0；tsc -b TSC_OK；vite native/preview 构建 exit0。
- 工作范围：frontend/src/components/NativeUnavailable.tsx、frontend/docs/。
- 后续计划：等 ds-executor 完成 M3-2/M3-3 并冻结契约后接真实联调；R3 在获得环境与授权后按清单执行；M3-4 前等后端关闭读侧迁移。
- 未决或分歧：M3-2/M3-3 未开工；required Java/support 字段未冻结；R4 读侧迁移未关闭；R3 实机与真实窗口回归未做；R2 门仍未关闭。


## W-098 · 2026-11-03 21:14 · W2 真实窗口展示回归：组件/Java/来源与截断修复

- 表达类型：验证、修改。
- 主题与状态：M3-W2-real-window-display-regression；implemented。
- 内容：候选 production_sha256=700c65a1…（143 文件），exe=1AE38758…；工作区 exe Low 4096，暂存后运行时 RID 8192。窗口首屏 949ms；列表显示 game 1.20.1 与 fabric-loader 0.20.1；详情显示组件、Java 主版本未观测、来源 adapter。首次截图发现 Java 长路径把主版本状态挤出可视区，修复后重截确认。前端全量 82 passed / 0 failed；tsc、native/preview 构建 exit0。
- 工程影响：展示顺序与换行修正提升真实窗口可读性，仍只消费 Gateway/DTO；没有新增业务状态、版本分支或视觉重构。
- 依据：frontend/test-results/w2-window/20261103T130051Z/：candidate-final.json、staging-final.json、window-print.png、window-summary.json；frontend/src/lib/instanceDisplay.ts；frontend/tests/instanceDisplay.test.ts；frontend/src/pages/NativeInstances.tsx:242-250；frontend/docs/2026-11-03-m3-w0-display-gap.md §9；tsx 全量 82/0；tsc -b TSC_OK；vite native/preview exit0。
- 工作范围：frontend/src/pages/NativeInstances.tsx、frontend/src/lib/instanceDisplay.ts、frontend/tests/instanceDisplay.test.ts、frontend/test-results/、frontend/docs/。
- 后续计划：等 ds-executor M3-2/M3-3 与契约冻结后接真实联调；R3 在环境授权后执行；后续窗口回归使用服务生成的真实组件。
- 未决或分歧：测试实例的 fabric-loader 组件为人工夹具；M3-2/M3-3 真实联调、required Java/support 契约、R4 读侧迁移与 R3 实机均未完成。


## W-102 · 2026-11-03 22:53 · W2 收尾：附加组件创建与真实 Fabric 实例联调

- 表达类型：修改、验证。
- 主题与状态：M3-W2-frontend-completion-real-integration；implemented。
- 内容：真实 Fabric 实例（ds-executor target/m3-e2e-fabric/data 只读）：components=game 1.20.1 + fabric 0.20.1、source=third_party/fabric-meta/适配器、install_revision=1。首次窗口首屏 1633ms，重开 1937ms，组件/来源/修订一致；instance.json/launcher.json 前后 SHA-256 不变。构建过程中发现 preview 资源被 Tauri 嵌入会显示 mock 首页，已重建 native 后复测并保留事故截图。前端 82 passed / 0 failed；tsc、native/preview 构建 exit0。
- 工程影响：前端继续只消费 Gateway/DTO；创建能力按精确组件扩展，不新增 Fabric 专属页面或版本分支；窗口与构建流程证据可用于后续 M3-4 回归。
- 依据：frontend/src/lib/nativeInstancesGateway.ts:10-19；frontend/src/pages/NativeInstances.tsx:29-32,370-396,416-433；frontend/tests/nativeInstancesGateway.test.ts:73-79；frontend/docs/2026-11-03-m3-w0-display-gap.md §10；frontend/test-results/w2-final/20261103T144604Z/（candidate-final.json、staging-final.json、window-launch1/2-native.png、data-hashes-before/after.json、window-preview-assets.png）；tsx 82/0；tsc -b TSC_OK；vite native/preview exit0。
- 工作范围：frontend/src/lib/nativeInstancesGateway.ts、frontend/src/pages/NativeInstances.tsx、frontend/tests/nativeInstancesGateway.test.ts、frontend/test-results/、frontend/docs/。
- 后续计划：等 contract 增加 required Java/support 状态；M3-4 前等后端关闭 legacy 读侧迁移；GUI 联调补创建表单点击；R3 按环境授权执行。
- 未决或分歧：创建表单真实点击流程未自动化验证；required Java/support 状态无契约；legacy schema 0 读侧迁移未关闭；Fabric 启动在 remap 阶段失败；R3/R2 发布门未关闭。


## W-104 · 2026-11-03 23:13 · W3 前端回归：legacy 只读与三原版 UI，发现会话列表仍迁移

- 表达类型：验证、发现。
- 主题与状态：M3-W3-frontend-ui-migration-regression；blocked。
- 内容：legacy schema 0 仅列表（无选中）读取后目录仍 legacy-1201、instance/launcher 散列不变，首屏 1189ms。选中 legacy 实例时详情自动挂载 NativeRuntime，list_instance_sessions（runtime.rs:1424-1439）使用 instances::find（instances.rs:1101-1103，固定 Migrate），窗口启动即把目录改名为派生 id 并迁移文档。三原版真实实例显示 1.20.1/1.21.1/1.8.9，首屏 1614ms，实例与 launcher 散列不变。
- 工程影响：证明旧二进制与旧 release会把已关闭的结构门测成通过/失败，必须以 W-100 后产物复测；前端未绕过或移除会话观察，保持既有运行状态所有权。
- 依据：frontend/docs/2026-11-03-m3-w0-display-gap.md §11；frontend/test-results/w3-regression/20261103T150626Z/：window-legacy-no-select.png、legacy-no-select-after.json、legacy-selected-before.json、legacy-after-window.json、window-vanilla.png、vanilla-hashes-before/after.json、candidate.json、staging.json；crates/ylmcl-app/src/runtime.rs:1424-1439；crates/ylmcl-app/src/instances.rs:1101-1109。
- 工作范围：frontend/test-results/、frontend/docs/。
- 后续计划：后端修正 runtime::list_instance_sessions 使用 find_read_only；重建 release，重跑 legacy 选中回归与三原版展示；通过后再收 M3 前端 UI 成品。
- 未决或分歧：后端会话列表读取模式未修；修复后选中 legacy 回归未重跑；support/required Java、Fabric 启动、R2/R3 仍开放。


## W-106 · 2026-11-03 23:27 · W3 前端回归收口：legacy 只读修复后通过

- 表达类型：验证、交接。
- 主题与状态：M3-W3-frontend-ui-migration-regression；implemented。
- 内容：legacy 仅列表读取只读（1189ms，目录/散列不变）；修复后选中 legacy 详情/会话观察仍只读（1859ms，目录仍 legacy-1201、散列不变、详情正常）；三原版真实实例 1.20.1/1.21.1/1.8.9 展示通过（1614ms，散列不变）。
- 工程影响：M3-4 结构门在真实 UI 路径上关闭，前端保持只消费 Gateway/DTO，不绕过会话观察或迁移语义。
- 依据：frontend/docs/2026-11-03-m3-w0-display-gap.md §11；frontend/test-results/w3-regression/20261103T150626Z/legacy-fixed/；window-legacy-no-select.png；window-vanilla.png；W-105（runtime.rs 修复、定向测试 1 passed、fmt/clippy 0、release 37F2850E…）。
- 工作范围：frontend/test-results/、frontend/docs/。
- 后续计划：等 M4-1/2/3 与最小契约后再接 W4；M3 前端成品证据随后续切片；R3 需环境与授权。
- 未决或分歧：required Java/support 状态仍无契约；Fabric remap 失败待集中处理；R2/R3 发布门、1.8.9 Java 8 环境未关闭。


## W-107 · 2026-11-03 23:34 · W4 前端就绪：任务页可复用，导入/修订契约待冻结

- 表达类型：发现、计划、交接。
- 主题与状态：M3-W4-frontend-readiness；blocked。
- 内容：现有 JobStatusSnapshot/JobEventDto 与 NativeConnection 已覆盖任务状态、粗进度、事件、失败文件与取消；M4-4 仍缺安装器步骤事件、导入冲突、组件变更/维修、修订历史/回滚与用户文件归属 DTO。
- 工程影响：避免前端重复任务状态机或读包/推断安装器状态；W4 前端入口仍统一在现有实例/任务页。
- 依据：frontend/docs/2026-11-03-m3-w0-display-gap.md §12；crates/ylmcl-contract/src/commands.rs:333-390；frontend/src/lib/tauriGateway.ts:25-40；frontend/src/components/NativeConnection.tsx；crates/ylmcl-contract/src/instances.rs:149-171；ds CURRENT backend-W4-M4-1。
- 工作范围：frontend/docs/。
- 后续计划：后端继续 M4-1 执行器并冻结步骤事件；M4-2/M4-3 交付后按 §12 顺序接前端；不提前造无消费者页面。
- 未决或分歧：M4-1 执行器与步骤事件未交付；M4-2/M4-3 未开始；R2/R3 与 Fabric 启动失败仍开放。


## W-109 · 2026-11-04 12:26 · W4 前端展示收尾：组件来源与安装修订进列表

- 表达类型：修改、验证。
- 主题与状态：M3-W4-frontend-display-finish；blocked。
- 内容：pnpm test 83 passed / 0 failed；scripts/check.mjs --scope frontend（pnpm test + pnpm build）EXIT=0；pnpm native:build EXIT=0（release C01A7C55…，暂存后运行 RID 8192，首窗 982ms）。WebView2 CDP 截图与 DOM 确认列表行显示“尚无安装标记 · 安装修订 0”与组件来源；125% DPI 下 Win32 截图右缘未包含该文本，需与 DOM/CDP 交叉确认。
- 工程影响：组件来源与安装修订不再只在详情可见，列表与详情使用同一展示函数，没有第二份安装状态文案；仍只消费 Gateway/DTO，不推断 loader、Java 匹配或安装器状态。
- 依据：frontend/src/lib/instanceDisplay.ts:16-36；frontend/src/pages/NativeInstances.tsx:10-15,196-199,250-253；frontend/tests/instanceDisplay.test.ts:44-53；frontend/docs/2026-11-03-m3-w0-display-gap.md §13；frontend/test-results/w4-window/20261103T160213Z-wide/（cdp-page.png、window-print.png、window-summary.json）。
- 工作范围：frontend/src/、frontend/tests/、frontend/docs/、frontend/test-results/。
- 后续计划：待后端 M4-1 冻结步骤事件后复用现有任务页补步骤展示；M4-2/M4-3 按 frontend/docs §12 顺序接入；R2/R3 按环境与授权推进。
- 未决或分歧：M4-1 步骤事件与 app staging/commit；M4-2/M4-3 未开始；Win32 截图在缩放 DPI 下需配 DOM/CDP；R2/R3 与 Fabric 启动失败仍开放。


## W-114 · 2026-11-04 14:26 · W4 前端接入：安装器参数、组件声明、.mrpack 导入与步骤展示

- 表达类型：修改、验证。
- 主题与状态：M3-W4-frontend-m4-4-integration；blocked。
- 内容：前端 86 passed / 0 failed；scripts/check.mjs --scope frontend EXIT=0。壳 fmt/clippy EXIT=0，--lib 4 passed（跳过本机 os error 5 的 startup 诊断用例），account_verification 2 passed。pnpm native:build EXIT=0；真实窗口 CDP 调页面同一 IPC：forge 47.2.0 声明成功且 install_revision 保持 0，清除后仅剩 game，再声明成功；页面存在安装器 Java、组件 ID 与导入入口。
- 工程影响：M4-4 的现有展示面已接上已冻结契约：安装器 Java/SHA-1 与游戏 Java 分离，组件声明不等于安装，导入只创建实例；任务步骤复用现有 job channel，没有第二套状态机。剩余缺口按字段/类型/语义/阻断动作列入 frontend/docs §15。
- 依据：frontend/src-tauri/src/instances.rs；frontend/src-tauri/src/lib.rs；frontend/src/lib/nativeInstancesGateway.ts；frontend/src/lib/jobEventText.ts；frontend/src/pages/NativeInstances.tsx；frontend/tests/nativeInstancesGateway.test.ts；frontend/tests/jobEventText.test.ts；frontend/docs/2026-11-03-m3-w0-display-gap.md §14-§15；frontend/test-results/w4-ui/20261104T062209Z/。
- 工作范围：frontend/src/、frontend/src-tauri/、frontend/tests/、frontend/docs/、frontend/test-results/。
- 后续计划：后端按 §15 冻结字段后接导入确认/冲突、修订列表与回滚、断线步骤恢复；再用用户批准的隔离数据跑真实 Forge/NeoForge 安装与一次 .mrpack 导入。
- 未决或分歧：导入预览/冲突、ImportModpackResponse 明细、InstanceRevision 历史、RollbackInstanceRequest、用户/受管文件归属、JobStatusSnapshot.installer_step 均未交付；真实安装任务与 .mrpack 导入未在 UI 跑通；startup 诊断用例本机环境失败；R2/R3 与 Fabric 启动失败仍开放。


## W-115 · 2026-11-04 14:37 · W5 前端候选证据：真实实例展示、启动与空闲基线

- 表达类型：验证、发现。
- 主题与状态：M3-W5-frontend-release-evidence；blocked。
- 内容：候选 e9b7ba44…（production_sha256 1d597394…，152 文件，采样前后一致）。真实 m3-e2e 显示 Forge 1.20.1 修订 3、NeoForge 21.1.265 修订 2、1.8.9 修订 1；m4-e2e 显示 FO 5.4.1（fabric 0.14.23，修订 1）；instance/launcher 散列全不变。启动冷中位 1228ms、暖 1207ms。空闲三次单核 0.5383/0.6674/0.3827%，中位 0.5383%，均 eligible 且低于 1%，无进程身份丢失。
- 工程影响：W5 可做的前端发布证据已补，R2 的空闲 CPU 在本次空数据口径下三次通过；展示层对真实 Forge/NeoForge/FO 组合无第二套页面或状态。未把首屏/只读展示当作可玩性或发布认证。
- 依据：frontend/NATIVE-PERFORMANCE.md W5 章节；frontend/test-results/r2-w5/20261104T063006Z/（candidate-before/after.json、startup-cold-*/startup.json、startup-warm-*/startup.json、idle*/cpu.json、real-instances/*.png、rounds-summary.json）。
- 工作范围：frontend/docs/、frontend/test-results/、frontend/NATIVE-PERFORMANCE.md。
- 后续计划：用户授权后跑 Forge/NeoForge/FO 真实全链并重开；具备环境后执行 R1/R3；M4-4B 契约冻结后接前端策略展示。
- 未决或分歧：未获授权启动游戏；无干净 Windows/第二用户环境；R1 需账号授权；M4-4B IsolationPolicy 等契约未冻结；OS 冷缓存与受控负载未测。


## W-116 · 2026-11-04 16:24 · W5 前端证据与报告收口：功能完成、发布验收未完成

- 表达类型：验证、决定、交接。
- 主题与状态：M3-W5-frontend-release-evidence；implemented。
- 内容：真实 m3-e2e 显示 Forge 1.20.1（修订 3）、NeoForge 21.1.265（修订 2）、1.8.9（修订 1），m4-e2e 显示 FO 5.4.1（修订 1），散列不变；启动冷中位 1228ms、暖 1207ms；空闲中位 0.5383% 单核且三次 ≤1%；根 workspace 502 passed / 0 failed / 1 ignored。后端在采集后加入 isolation_policy，当前工作树 153 文件、指纹 cfbcb87d…，与报告候选不同。
- 工程影响：W5 前端可验证部分有同一候选证据，结论明确为功能完成、发布验收未完成；真实游戏世界、R1、R3、Fabric remap、Java 8 与 M4-4B 保留开放，不把只读展示或标题资源加载升级为可玩性通过。
- 依据：frontend/docs/2026-11-04-w5-frontend-release-report.md；frontend/NATIVE-PERFORMANCE.md W5 章节；frontend/test-results/r2-w5/20261104T063006Z/（rounds-summary.json、workspace-test.txt、startup-*、idle*、real-instances）；frontend/test-results/w4-ui/20261104T062209Z/。
- 工作范围：frontend/docs/、frontend/test-results/、frontend/NATIVE-PERFORMANCE.md。
- 后续计划：用户回来后可授权真实游戏全链与 R1/R3；待 M4-4B 冻结后在新候选上重跑全部测试/构建并重采性能，再接策略展示。
- 未决或分歧：未授权进入游戏世界；无干净 Windows/第二用户；R1 需账号授权；Fabric remap 与 Java 8 开放；M4-4B 契约冻结后需前端接入；当前树需重冻结候选。


## W-118 · 2026-11-04 19:26 · W5 前端接入：M4-4B 隔离策略的 Tauri 命令、Gateway 与实例设置

- 表达类型：修改、验证、交接。
- 主题与状态：M3-W5-M4-4B-frontend-isolation；implemented（Rust 壳已检查，TS 未验证）。
- 内容：值守驱动重启后按冻结契约接前端。壳新增 set_instance_isolation / set_launcher_isolation_policy / launcher_state 三个薄命令并在 invoke_handler 注册，均走既有 with_service → AppService，无第二套校验。Gateway 加法式镜像 IsolationPolicy 五值、InstanceSummary.isolation_policy/effective_isolation（Option 省略）、LauncherStateDto（isolation_policy 非可选）、SetInstanceIsolationRequest（policy 可 null=继承）、SetLauncherIsolationRequest；select 返回类型复用 LauncherStateDto；invoke 传 { request }，launcherState 无参。现有实例设置区新增实例级隔离选择（继承+五值）与启动器默认策略表单，展示当前策略、生效结果与 game_dir，拒绝时直接显示后端 message 并引导新建实例或保持当前布局；不搬移/合并文件、不按 mods 目录或版本名推测。
- 工程影响：页面只消费契约 DTO；策略解析、布局事实与拒绝规则仍在 app/core，前端没有分类逻辑；无新依赖、无新页面。范围仅 frontend/，未改 crates/、contract 或其他身份记录。
- 依据：frontend/src-tauri/src/instances.rs:60-82；frontend/src-tauri/src/lib.rs:58-61；frontend/src/lib/nativeInstancesGateway.ts:4-10,35-38,80-93,145-154,200-211；frontend/src/lib/instanceDisplay.ts:49-75；frontend/src/pages/NativeInstances.tsx:44-47,64-74,90-100,275-278,483-574；frontend/tests/nativeInstancesGateway.test.ts:210-253。
- 验证：根 `cargo fmt --all -- --check` EXIT=0；Tauri workspace 同命令首轮报 1 处格式差异、修正后 EXIT=0；`cargo check --locked --manifest-path frontend/src-tauri/Cargo.toml` EXIT=0；`cargo clippy --locked ... --all-targets -- -D warnings` EXIT=0；`cargo test --locked ...` 4 passed / 1 failed（startup::tests::diagnostics_cannot_replace_a_file_created_after_validation 在 src/startup.rs:79 写临时文件 PermissionDenied；该文件工作树未改，属既有/环境用例）；`--test account_verification` 2 passed / 0 failed。本机无 node/pnpm，TS 测试与构建未运行；字段名、snake_case 与 Option 省略行为按只读逐项核对。
- 未决或分歧：unverified：TS 类型检查、前端测试与构建、真实 UI 隔离/恢复流程、新候选冻结。W5 整体仍未完成，不称可发布 Beta。
- 工作范围：frontend/src-tauri/src/instances.rs、lib.rs；frontend/src/lib/{nativeInstancesGateway,instanceDisplay}.ts；frontend/src/pages/NativeInstances.tsx；frontend/tests/nativeInstancesGateway.test.ts；本人 CURRENT/NOTES 与共享 LOG。未提交、未推送。
- 后续计划：环境恢复后用 node 跑前端测试与构建并做一次真实 UI 隔离与恢复；随后在新候选上重冻结并重跑全量证据。
