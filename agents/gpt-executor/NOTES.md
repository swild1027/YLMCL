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
