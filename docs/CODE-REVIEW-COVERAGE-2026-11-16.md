# 全仓逐文件审查覆盖

源树固定为 main `0e192e6b0401858b24ad7a593623051894dba343` 和候选 `0b5b0289a86686c73dd6c866278a80e32e21ac77`。两棵树在用路径 457 个，主仓 374 个，候选 455 个。清单按 Git 路径和 blob 归属核对。

398 个文本路径全部收到逐段审查记录，共 531 段。改动文件用候选全文及由候选指向 main 的 Git 差异核对。59 个数据、锁文件、素材和空目录标记按格式、校验及相关消费者检查。另逐一校验 385 个历史归档路径的 Git 内容，其中 Markdown 245 个、JSON 116 个、TXT 24 个，两树内容相同。仓库工具还核验了档案清单登记的 328 份副本。

下列 Git blob 前缀用于定位内容。两树相同的源码只列一次。短横线表示该路径在对应提交缺席。逐段检查记录来自 OMP DeepSeek V4.1 Flash（high）的只读文本审查，主控核验归属、取舍发现并补充运行证据。

[审查意见与复现结果](CODE-REVIEW-2026-11-16.md)

| 模块 | 在用路径 | 文本检查段 |
| --- | ---: | ---: |
| React 入口、状态库和渲染 | 48 | 59 |
| React 组件 | 40 | 54 |
| React 页面和页面样式 | 25 | 36 |
| Tauri 和 CLI | 44 | 56 |
| 版本规划核心和 Rust contract | 28 | 39 |
| 应用层获取与账号身份 | 24 | 36 |
| 应用层任务和本地状态 | 36 | 54 |
| 下载、编排和存储 | 48 | 74 |
| 前端测试、脚本、构建、CI 和项目资料 | 164 | 123 |

## React 入口、状态库和渲染

| 路径 | 类型 | main blob | 候选 blob | 检查记录 |
| --- | --- | --- | --- | --- |
| `frontend/src/App.tsx` | 源码 | 2736cc6a77 | 5926764f44 | [0308] 核对 App 的 hash 路由、版本页、快捷键作用域与 onOpenJob 回调。[0309] 反向比对 App 的 NativeInstallProvider/ErrorBoundary 与 nativeJobId 差异 |
| `frontend/src/assets/temurin-official.png` | 媒体和压缩包 | — | cf9db46bc9 | PNG 591 × 592，解压通过 |
| `frontend/src/env.d.ts` | 源码 | faa43b28b2 | faa43b28b2 | [0364] 检查 Vite 与原生/启动探测全局声明 |
| `frontend/src/lib/acquisition.ts` | 源码 | e3ebe7797c | 6fa0a29c25 | [0365] 检查契约 v2 类型、样本形状校验与空目录约束。[0366] 反向比对删除 version_details 后的形状校验范围 |
| `frontend/src/lib/authAttemptObserver.ts` | 源码 | 6f69583269 | 6f69583269 | [0367] 检查轮询终止、abort 等待与取消路径 |
| `frontend/src/lib/authStartController.ts` | 源码 | 80e70fe279 | 80e70fe279 | [0368] 检查启动版本号竞争与迟到结果取消 |
| `frontend/src/lib/data.ts` | 源码 | 8364d29eb2 | 8364d29eb2 | [0369] 检查预览设置/实例/任务/资源样本字段 |
| `frontend/src/lib/downloadCenter.ts` | 源码 | 2a137925fd | 2a137925fd | [0370] 检查 hash 分类解析与下载链接生成 |
| `frontend/src/lib/downloadStages.ts` | 源码 | — | 4addc932cf | [0371] 检查阶段状态/文案映射与速率格式 |
| `frontend/src/lib/eventTail.ts` | 源码 | 03839e7ff8 | 03839e7ff8 | [0372] 检查事件尾部上限与数组追加拷贝 |
| `frontend/src/lib/gateway.ts` | 源码 | 3c290971bb | 5eb835d9bf | [0373] 核对预览 Gateway 的持久化校验、账号去重与任务状态迁移。[0374] 反向比对 getErrorMessage 丰富映射与候选简化实现 |
| `frontend/src/lib/instanceDisplay.ts` | 源码 | 32a56d7b34 | 32a56d7b34 | [0375] 核对实例来源/组件/隔离文案不推断支持状态 |
| `frontend/src/lib/jobEventText.ts` | 源码 | 0b5a62687a | 0b5a62687a | [0376] 核对任务事件文本字段投影与进度丢弃计数 |
| `frontend/src/lib/launcherAppearance.ts` | 源码 | c82f9a4dd7 | c82f9a4dd7 | [0377] 检查外观读取/写入本地存储及主题值回退 |
| `frontend/src/lib/nativeAccountsGateway.ts` | 源码 | c7b7940fe0 | 8653e7519f | [0378] 核对账号命令封装、授权快照与 LittleSkin 请求。[0379] 反向比对主分支移除 LittleSkin 网关方法 |
| `frontend/src/lib/nativeAccountStore.ts` | 源码 | f8ccca82f6 | f8ccca82f6 | [0380] 检查账号 store 的 revision 竞争、刷新与删除回滚 |
| `frontend/src/lib/nativeAcquisitionGateway.ts` | 源码 | 88a0daf012 | 1924e1110e | [0381] 核对 create_and_install 提交与 job 发布。[0382] 反向比对候选发布安装任务、主分支仅返回 |
| `frontend/src/lib/nativeAppearanceGateway.ts` | 源码 | e74975609b | e74975609b | [0383] 核对外观目标键、快照与更新请求 wire |
| `frontend/src/lib/nativeAppearanceStore.ts` | 源码 | 04b56689c8 | 04b56689c8 | [0384] 检查外观 store 的 PNG 编解码、账号类型与竞态 |
| `frontend/src/lib/nativeCatalogGateway.ts` | 源码 | b2e8e4de10 | b2e8e4de10 | [0385] 核对目录网关解析与游戏版本一致性 |
| `frontend/src/lib/nativeDownloadTasks.ts` | 源码 | — | 41d83b19ae | [0386] 检查任务观察器串行轮询、代际与快照发布 |
| `frontend/src/lib/nativeInstancesGateway.ts` | 源码 | 2a2a3a538e | ee48786f0d | [0387] 核对实例网关 launch/install/import 参数与 job 发布。[0388] 反向比对主分支 import 返回实例并显式安装 |
| `frontend/src/lib/nativeInstanceStore.ts` | 源码 | f8526192a4 | a96a2a4489 | [0389] 检查实例 store 的刷新失败、取消与导入任务。[0390] 反向比对主分支导入后选中实例再安装 |
| `frontend/src/lib/nativeJavaGateway.ts` | 源码 | — | a002fd93e0 | [0391] 核对 Java 清单、目录、任务提交与路径显示 |
| `frontend/src/lib/nativeLocalModsGateway.ts` | 源码 | 6c4feb72f8 | 54d0c8796f | [0392] 检查本地 Mod 列表、更新传输、删除与导出。[0393] 反向比对主分支去掉 Mod 更新等待封装 |
| `frontend/src/lib/nativeModpackDrop.ts` | 源码 | 08da84baca | cab05bcaae | [0394] 检查拖放路径校验、并发锁与任务回调。[0395] 反向比对主分支仅接受 .mrpack 的限制 |
| `frontend/src/lib/nativeResourceGateway.ts` | 源码 | 386e8d8e1f | d870285554 | [0396] 检查资源搜索/文件/安装/整合包的网关分流。[0397] 反向比对主分支移除传输包装与安装器 Java |
| `frontend/src/lib/nativeTransferActivity.ts` | 源码 | — | 74234c0874 | [0398] 检查任务观察启动、传输等待与后台错误广播 |
| `frontend/src/lib/nativeVersionsGateway.ts` | 源码 | ccdc0259e0 | 6dbd2bb47d | [0399] 检查版本池/扫描启动、封面、设置与启动缓存。[0400] 反向比对主分支移除 java_auto 覆盖字段 |
| `frontend/src/lib/resourcePresentation.ts` | 源码 | dcd54f2aac | dcd54f2aac | [0401] 检查版本排序、下载量/日期与加载器文案 |
| `frontend/src/lib/runtimeGateway.ts` | 源码 | 7c02e2e622 | 7c02e2e622 | [0402] 核对构建时 Gateway 选择与原生失败不回落 |
| `frontend/src/lib/skinNavigation.ts` | 源码 | 4d44f41bbc | 4d44f41bbc | [0403] 检查皮肤站打开与离线皮肤目录创建 |
| `frontend/src/lib/skins.ts` | 源码 | 17a36f0a63 | 17a36f0a63 | [0404] 检查 PNG 校验、旧皮肤镜像与默认皮肤 |
| `frontend/src/lib/startupProbe.ts` | 源码 | 3f43041210 | 3f43041210 | [0405] 检查启动探针仅原生显式开启且只发一次 |
| `frontend/src/lib/statusRefresh.ts` | 源码 | b56f3df5cd | b56f3df5cd | [0406] 检查状态刷新节流、单飞行与 abort 清理 |
| `frontend/src/lib/store.ts` | 源码 | 454c815af1 | 454c815af1 | [0407] 检查预览 store 行复用、账号/设置快照与竞态 |
| `frontend/src/lib/tauriGateway.ts` | 源码 | 82da5a99ed | 7bcc663ee0 | [0408] 检查 Tauri 传输、任务事件通道与原生网关占位。[0409] 反向比对主分支移除任务 activity 字段 |
| `frontend/src/lib/types.ts` | 源码 | d463dcc69e | d463dcc69e | [0410] 核对前端视图模型与 Gateway 接口边界 |
| `frontend/src/lib/vanilla26/font.ts` | 源码 | 96f893d8fb | 96f893d8fb | [0411] 检查原版字体取字宽、缓存与名称牌顶点 |
| `frontend/src/lib/vanilla26/geometry.ts` | 源码 | 5c49f6c02d | 5c49f6c02d | [0412] 检查人物部件 UV、外层膨胀与头身旋转 |
| `frontend/src/lib/vanilla26/gl.ts` | 源码 | 3c82ecd72e | 3c82ecd72e | [0413] 检查 WebGL 着色器编译、纹理参数与错误 |
| `frontend/src/lib/vanilla26/inventory.ts` | 源码 | af1890c719 | af1890c719 | [0414] 检查物品栏鼠标姿态与正交投影常量 |
| `frontend/src/lib/vanilla26/math.ts` | 源码 | b2fbb2461a | b2fbb2461a | [0415] 检查矩阵乘法、透视、轨道相机与旋转 |
| `frontend/src/lib/vanilla26/profile.ts` | 源码 | 13883dc587 | 13883dc587 | [0416] 核对 26.2 原版比例与名称牌锚点常量 |
| `frontend/src/lib/vanilla26/scene.ts` | 源码 | d52745fc15 | d52745fc15 | [0417] 检查场景纹理加载、按需绘制与资源释放 |
| `frontend/src/main.tsx` | 源码 | 693ac2e709 | 693ac2e709 | [0418] 检查 StrictMode 挂载与根节点入口 |
| `frontend/src/styles.css` | 源码 | 38cfd49f69 | 38cfd49f69 | [0455] 检查全局层级、对话框/列表/响应式样式 |
| `frontend/src/window.ts` | 源码 | 8d4a139840 | 8d4a139840 | [0456] 检查关窗拦截、最小化与窗口动作分支 |

## React 组件

| 路径 | 类型 | main blob | 候选 blob | 检查记录 |
| --- | --- | --- | --- | --- |
| `frontend/src/components/account-native.css` | 源码 | 09ac8f6914 | 8312488f4c | [0310] 核对账号行栅格、头像裁切、设备授权的 CSS 所有权。[0311] 反向比对候选 grid 行与主 flex 行在重授权下的排布 |
| `frontend/src/components/AccountDialog.tsx` | 源码 | da6c9691b2 | da6c9691b2 | [0312] 检查演示账号增删、皮肤面板、类型切换与提交禁用 |
| `frontend/src/components/AppearanceSettings.tsx` | 源码 | 674803fe8f | 674803fe8f | [0313] 检查主题/配色/减少动效是否直通 appearance 和 DOM |
| `frontend/src/components/CreateDialog.tsx` | 源码 | b50848cdaf | b50848cdaf | [0314] 检查预览创建/导入的两步流程、文件名语义与禁用 |
| `frontend/src/components/Dialog.tsx` | 源码 | 70fd2b492f | e8369e8af9 | [0315] 检查 Dialog 的 showModal 生命周期、关闭动画与焦点。[0316] 反向比对候选/主 dismissible 对忙碌对话框的关闭权限 |
| `frontend/src/components/DownloadLinkDialog.tsx` | 源码 | — | faddd88907 | [0317] 检查直链/SHA-1 校验、目录选择与重复提交锁 |
| `frontend/src/components/ErrorBoundary.tsx` | 源码 | dac4298c3e | dac4298c3e | [0318] 检查渲染异常兜底是否覆盖工作区并可重载 |
| `frontend/src/components/InstanceDialog.tsx` | 源码 | 216b787483 | 216b787483 | [0319] 检查预览实例标签页、配置保存、内容与删除确认 |
| `frontend/src/components/JavaPathField.tsx` | 源码 | — | 54f1bf5bcf | [0320] 检查 Java 清单加载、已知/自定义路径与折叠触发 |
| `frontend/src/components/LaunchDialog.tsx` | 源码 | 5f8b1d182e | 5f8b1d182e | [0321] 检查预览启动状态机和失败/完成分支 |
| `frontend/src/components/NativeAccountControls.tsx` | 源码 | 1a99cc8903 | 859e5b0893 | [0322] 检查账号控件的加载/刷新/错误与 LittleSkin 标识。[0323] 反向比对候选/主的小皮肤站身份与 provider 类名 |
| `frontend/src/components/NativeAccountDialog.tsx` | 源码 | 4e34fbf8e5 | 04c139a22a | [0324] 检查设备授权、取消、小皮肤登录、选择与移除。[0325] 反向比对账号面板的 LittleSkin、离线行与重授权入口 |
| `frontend/src/components/NativeAcquireForm.tsx` | 源码 | c78e698ea5 | cc00a70856 | [0326] 检查草稿恢复、dedupe_key、提交锁与组件匹配。[0327] 反向比对 JavaPathField/禁用参数与空版本提前返回 |
| `frontend/src/components/NativeConnection.tsx` | 源码 | c5ced377ed | 96df0a4242 | [0328] 检查任务卡阶段/速率/控制按钮/链接下载与日志。[0329] 反向比对完整任务列表与单任务状态视图的订阅 |
| `frontend/src/components/NativeCreateDialog.tsx` | 源码 | ffebb18523 | ffebb18523 | [0330] 检查版本目录拉取、创建/选中顺序与表单约束 |
| `frontend/src/components/NativeDownloadActivity.tsx` | 源码 | — | cbf4395ae0 | [0331] 检查安装 Provider 的观察启动、实例刷新与浮动指示 |
| `frontend/src/components/NativeInstanceEditor.tsx` | 源码 | a0b7186b4d | 52eb1c9533 | [0332] 检查版本设置保存、封面、删除、组件安装与草稿合并。[0333] 反向比对 PathField 替换与编辑弹窗 dismissible |
| `frontend/src/components/NativeLocalDeleteDialog.tsx` | 源码 | f9c06401be | 7006bd8b23 | [0334] 检查删除预览范围、忙碌关闭与后台删除继续。[0335] 反向比对删除中取消/关闭禁用与继续删除文案 |
| `frontend/src/components/NativePlayer.tsx` | 源码 | a2dd6f9fc0 | 39e7ac7a6b | [0336] 检查账号/实例/离线外观目标解析与皮肤入口。[0337] 反向比对主候选移除 LittleSkin 身份分支 |
| `frontend/src/components/NativePlayerPreview.tsx` | 源码 | a850380a83 | a850380a83 | [0338] 检查真实外观读写、PNG 导入、模型与默认皮肤 |
| `frontend/src/components/NativeRuntime.tsx` | 源码 | b9f49ba74d | e18536d86e | [0339] 检查启动、缺失 Java 弹窗、会话轮询与日志读取。[0340] 反向比对主候选移除 Java 回退与 issues 错误呈现 |
| `frontend/src/components/NativeUnavailable.tsx` | 源码 | 0b3a47e711 | 0b3a47e711 | [0341] 检查未接入路由的提示文案与可用能力声明 |
| `frontend/src/components/NativeVersionExport.tsx` | 源码 | 70bee788c3 | 70bee788c3 | [0342] 检查导出路径选择、结果/skipped 展示与忙碌 |
| `frontend/src/components/NativeVersionMods.tsx` | 源码 | 72b0b5186f | 6be601e3c9 | [0343] 检查筛选、更新检查、删除、批量启停与更新提交。[0344] 反向比对更新错误处理、后台下载与对话框关闭约束 |
| `frontend/src/components/NativeVersionOverrides.tsx` | 源码 | 813365e309 | 47cd152395 | [0345] 检查内存预览、登录方式、Java/GC 与覆盖项保存。[0346] 反向比对 PathField 替换对游戏 Java 覆盖字段 |
| `frontend/src/components/NativeWorkspace.tsx` | 源码 | 0514ffac57 | 83afa17039 | [0347] 检查路由页、版本编辑、导入弹窗与删除后刷新。[0348] 反向比对导入错误捕获、busy 与 Dialog 关闭逻辑 |
| `frontend/src/components/NumericSlider.tsx` | 源码 | 7bc7180b29 | 7bc7180b29 | [0349] 检查 range/number 双向值同步与边界 |
| `frontend/src/components/PathField.tsx` | 源码 | f00f95b0e5 | f00f95b0e5 | [0350] 检查浏览选择、错误提示、required 与 disabled |
| `frontend/src/components/player-model.css` | 源码 | 1d90030d0a | 1d90030d0a | [0351] 检查人物/头像像素裁切与响应式高度 |
| `frontend/src/components/PlayerModel.tsx` | 源码 | da9463e748 | 1dbcd8fa6d | [0352] 检查场景创建/销毁、皮肤更新与全局指针追踪。[0353] 反向比对错误回调与 getErrorMessage 的接入 |
| `frontend/src/components/PlayerPreviewDialog.tsx` | 源码 | 429bae24dd | 429bae24dd | [0354] 检查拖拽旋转节流、键盘控制与皮肤面板 |
| `frontend/src/components/Reveal.tsx` | 源码 | 9eb6156590 | 9eb6156590 | [0355] 检查按需挂载/惰性与 open 状态同步 |
| `frontend/src/components/skin-preview.css` | 源码 | 3a1d0a5137 | 3a1d0a5137 | [0356] 检查预览布局、纹理坐标与窄屏切换 |
| `frontend/src/components/SkinAvatar.tsx` | 源码 | 3fced8d381 | 3fced8d381 | [0357] 检查头像纹理失败回退与裁切位置 |
| `frontend/src/components/SkinChangePanel.tsx` | 源码 | fba152b0fa | fba152b0fa | [0358] 检查本地/在线皮肤入口、模型切换与清理 |
| `frontend/src/components/Terrain.tsx` | 源码 | d86b4324c2 | d86b4324c2 | [0359] 检查四套配色与封面 aria 标签 |
| `frontend/src/components/VersionFacts.tsx` | 源码 | — | e028b0bd4e | [0360] 检查发行通道与发布时间格式化边界 |
| `frontend/src/components/VersionPoolPicker.tsx` | 源码 | 741fc5c8ff | 741fc5c8ff | [0361] 检查悬停/固定开合、焦点离场与选择回调 |
| `frontend/src/components/VirtualGrid.tsx` | 源码 | 27e732dec8 | 27e732dec8 | [0362] 检查列数测量、行映射与 resize 观察 |
| `frontend/src/components/VirtualList.tsx` | 源码 | a585de693b | a585de693b | [0363] 检查可视窗口、overscan 与滚动复位 |

## React 页面和页面样式

| 路径 | 类型 | main blob | 候选 blob | 检查记录 |
| --- | --- | --- | --- | --- |
| `frontend/src/pages/AcquisitionSample.tsx` | 源码 | 2299369329 | 2299369329 | [0419] 预览样本页：样本解析、切换游戏版本清空组件、按钮禁用与冲突提交判定 |
| `frontend/src/pages/download-center.css` | 源码 | 03748790b3 | 124ee0ce6a | [0420] 下载中心样式：目录、发行版与游戏组件行的类名使用覆盖。[0421] 反向差异：候选保留分组组件样式，主分支改为版本字段与组件行布局 |
| `frontend/src/pages/DownloadCenter.tsx` | 源码 | 1627a0190a | 7d11e27ebf | [0422] 下载中心：分类导航、预览/原生分支、任务面板常驻挂载与滚动复位。[0423] 文案差异：导航项与页头说明变更，无逻辑或状态路径影响 |
| `frontend/src/pages/Downloads.tsx` | 源码 | 4b4ec0f15b | be6acf6f00 | [0424] 下载管理：任务筛选、暂停恢复取消动作、busy 与错误展示。[0425] 预览提示文案变更，动作禁用条件与任务状态机未变 |
| `frontend/src/pages/Home.tsx` | 源码 | c6611e7d8e | c6611e7d8e | [0426] 主页面：实例回退选择、任务计数、导航回调与加载/空分支 |
| `frontend/src/pages/Instances.tsx` | 源码 | 78e9cea08e | 78e9cea08e | [0427] 实例库：延迟搜索、收藏过滤、排序、虚拟列表与网格切换 |
| `frontend/src/pages/local-versions.css` | 源码 | 8580901d48 | 8580901d48 | [0428] 版本库样式：池选择器、编辑器页签、Mod 行与窄屏布局覆盖 |
| `frontend/src/pages/native-product.css` | 源码 | e6a405a997 | 0a9125bc1f | [0429] 原生样式：下载阶段动画、进度条、Java 与任务面板类名定义。[0430] 反向差异：主分支移除下载阶段等样式并改用原生 progress |
| `frontend/src/pages/NativeGameCatalog.tsx` | 源码 | 6ca0240a4b | 1f32cfc36c | [0431] 候选游戏目录：分组懒渲染、组件选择校验与版本请求竞态守卫。[0432] 主分支游戏目录：频道重建选择、组件下拉与常量请求体 |
| `frontend/src/pages/NativeInstances.tsx` | 源码 | cd868f849c | d08d81244b | [0433] 原生开始页：实例搜索短名单、安装失败展示与启动探针清理。[0434] 文案与错误取值差异：整合包提示、issue 直读 message |
| `frontend/src/pages/NativeJava.tsx` | 源码 | — | 8910975755 | [0435] Java 页：库存代际、自动扫描、实例状态查询与删除预览 |
| `frontend/src/pages/NativeMaintenance.tsx` | 源码 | fa364d1222 | 49665f6856 | [0436] 维护页：java/tools 双模式、实例选择与运行时组件挂载。[0437] 主分支维护页：Java 模式改为实例清单与设置跳转 |
| `frontend/src/pages/NativeResourceSearch.tsx` | 源码 | 688975429f | 688975429f | [0438] 资源搜索：条件对象依赖、适配过滤、分页追加与焦点恢复 |
| `frontend/src/pages/NativeSettings.tsx` | 源码 | 0ca5f5c770 | 0ca5f5c770 | [0439] 设置页：默认隔离、并发限速校验与 CurseForge 密钥提交 |
| `frontend/src/pages/NativeVersionLibrary.tsx` | 源码 | e2aae2df52 | e2339c6a21 | [0440] 版本库：发现与轮询合并池、managed 行投影、分组渲染与取消。[0441] 反向差异：DiskVersionCover 导出收窄、issue 文案直读 |
| `frontend/src/pages/ResourceDetail.tsx` | 源码 | 231cebb785 | 630fe33716 | [0442] 资源详情：版本加载器筛选、分页追加、错误重试与外链打开。[0443] 反向差异：成功后关闭弹窗、改用 dateLabel 与渠道映射 |
| `frontend/src/pages/ResourceDownloadDialog.tsx` | 源码 | ff9152a90c | af3b8c80e2 | [0444] 下载确认：目标实例匹配、世界选择、pack/install 与错误路径。[0445] 反向差异：主分支拆分 pack 与 install、保留弹窗并锁关闭 |
| `frontend/src/pages/ResourceProjectSummary.tsx` | 源码 | c358e33f2c | c358e33f2c | [0446] 项目摘要：图标加载态、版本区间、下载量与更新时间投影 |
| `frontend/src/pages/Resources.tsx` | 源码 | a34630a0c1 | a34630a0c1 | [0447] 预览资源页：过滤排序 useMemo、虚拟列表与选中详情面板 |
| `frontend/src/pages/ResourceTools.tsx` | 源码 | d4cb314022 | c9681e6167 | [0448] 已装资源与导入：回执启停移除、导入错误处理缺失。[0449] 反向差异：主分支补 catch 与成功关窗、移除路径选择器 |
| `frontend/src/pages/Runtime.tsx` | 源码 | 8edef10e86 | 8edef10e86 | [0450] 运行时演示页：模拟扫描添加安装、路径偏好保存与匹配提示 |
| `frontend/src/pages/secondary.css` | 源码 | 498d1702e8 | 498d1702e8 | [0451] 二级页样式：工具条、下载汇总、资源行与设置布局类名 |
| `frontend/src/pages/Settings.tsx` | 源码 | 1d6e661bed | 1d6e661bed | [0452] 设置页：脏检查、代理限速校验、附加目录示例与密钥内存态 |
| `frontend/src/pages/tools.css` | 源码 | 4aeb0da1ec | 4aeb0da1ec | [0453] 工具页样式：运行时面板、Java 版本选项与响应式断点 |
| `frontend/src/pages/Tools.tsx` | 源码 | d547f74cb5 | d547f74cb5 | [0454] 工具页：标签键盘切换、演示备份回收站日志与诊断报告 |

## Tauri 和 CLI

| 路径 | 类型 | main blob | 候选 blob | 检查记录 |
| --- | --- | --- | --- | --- |
| `crates/ylmcl-cli/Cargo.toml` | 配置 | b109f2e8b1 | b109f2e8b1 | [0102] 核对 CLI 依赖与 dev 依赖边界，确认二进制不链接 orchestrator。 |
| `crates/ylmcl-cli/src/catalog.rs` | 源码 | da0bae2346 | da0bae2346 | [0103] 检查 catalog 参数互斥、limit 上限、动作与 URL 覆盖的诊断用途。 |
| `crates/ylmcl-cli/src/config.rs` | 源码 | d18ff834ff | 2ef1486eaa | [0104] 检查并发预设、配置读取、来源优先级和错误分支的实际生效。。[0105] 比对 main 的 128 并发标签、守卫语义与测试断言是否一致。 |
| `crates/ylmcl-cli/src/create_install.rs` | 源码 | 1e45b023f4 | 1e45b023f4 | [0106] 检查 create-install 必填参数、组件拆分和来源模式校验。 |
| `crates/ylmcl-cli/src/instance.rs` | 源码 | a8be99d825 | 6d20f82845 | [0107] 检查 instance 各动作的必填项、互斥标志、导入与启动参数投影。。[0108] 核对实例导入帮助文本与实际支持的 .mrpack 路径表述差异。 |
| `crates/ylmcl-cli/src/java.rs` | 源码 | — | 761b0d2677 | [0109] 检查 Java 命令的动作参数、目录缓存、任务等待和退出码。 |
| `crates/ylmcl-cli/src/lib.rs` | 源码 | 04303016cd | 350640bcb6 | [0110] 检查 CLI 公共解析、安装/启动互斥标志、路径准备与导出函数。。[0111] 比对顶层 usage 在 main 中移除 tasks/java 后的命令覆盖范围。 |
| `crates/ylmcl-cli/src/main.rs` | 源码 | b7d98dbec4 | 81ec45bff5 | [0112] 检查 main 分发、任务/实例/认证/资源/模组路径及终端事件写入。。[0113] 检查版本扫描、模组列表/更新、目录投影和事件写入的实现。。[0114] 比对 main 删除 tasks/java、数据目录、Completed 与实例覆盖字段。 |
| `crates/ylmcl-cli/src/mods.rs` | 源码 | 99ad0366c6 | 99ad0366c6 | [0115] 检查 mods 动作必填参数、更新身份字段和重复标志校验。 |
| `crates/ylmcl-cli/src/resources.rs` | 源码 | 814677c802 | 814677c802 | [0116] 检查资源搜索/安装目标、world 条件、收据与 SHA1 校验。 |
| `crates/ylmcl-cli/src/tasks.rs` | 源码 | — | e2b56568d4 | [0117] 检查 tasks 子命令参数、ID 必填、URL 配方与数据目录。 |
| `crates/ylmcl-cli/src/update.rs` | 源码 | cd0e2f2260 | cd0e2f2260 | [0118] 检查更新清单 schema、SemVer 比较、URL/SHA 校验和四结果。 |
| `crates/ylmcl-cli/src/version.rs` | 源码 | bd994aa85c | bd994aa85c | [0119] 核对产品名、版本常量、user agent 与 --version 的唯一来源。 |
| `crates/ylmcl-cli/src/versions.rs` | 源码 | 75f6530f73 | 71ba803274 | [0120] 检查 versions 动作、设置合并、登录映射和删除确认参数。。[0121] 比对 main 设置合并时 java_auto 字段的保留或丢失。 |
| `crates/ylmcl-cli/tests/catalog_cli.rs` | 测试或示例 | 2015f741cd | 2015f741cd | [0122] 检查 catalog CLI 受控 HTTP 夹具的解析、排序和失败退出码。 |
| `crates/ylmcl-cli/tests/cli_args.rs` | 测试或示例 | ad6249c48e | 14af33173a | [0123] 检查 CLI 参数测试、终端门、事件分类与启动退出码覆盖。。[0124] 比对 main 删除 tasks 测试及事件字段、gc 投影后的断言变化。 |
| `crates/ylmcl-cli/tests/create_install_cli.rs` | 测试或示例 | adffb88001 | 08c442c3bd | [0125] 检查 create-install 组件解析与跨进程去重恢复测试。。[0126] 比对 main 去掉 resumed 场景的 job_id 一致性断言。 |
| `crates/ylmcl-cli/tests/instance_cli.rs` | 测试或示例 | f648c45315 | f648c45315 | [0127] 检查实例 CLI 重开、会话冲突、文件锁和丢失会话隔离测试。 |
| `crates/ylmcl-cli/tests/resources_cli.rs` | 测试或示例 | 39c0026a2d | 39c0026a2d | [0128] 检查资源 CLI 必填、limit、收据与管理动作参数测试。 |
| `crates/ylmcl-cli/tests/terminal_line.rs` | 测试或示例 | 0d5ce7c322 | 0d5ce7c322 | [0129] 检查 panic 只写一条终端 NDJSON 的进程级测试。 |
| `frontend/src-tauri/.gitignore` | 配置 | 1bea80ceea | 1bea80ceea | [0280] 确认 src-tauri 忽略 target 与 gen/schemas 生成目录。 |
| `frontend/src-tauri/build.rs` | 源码 | 38b1747bef | 38b1747bef | [0281] 检查 8MiB 虚拟栈链接参数只作用于 ylmcl-desktop 二进制。 |
| `frontend/src-tauri/capabilities/main-window.json` | 配置 | 8771850cc5 | 8771850cc5 | [0282] 检查能力集只开放窗口控制与限定的 opener、fs 皮肤路径。 |
| `frontend/src-tauri/Cargo.lock` | 依赖锁文件 | ad55448a69 | 14c31e85a2 | candidate Cargo 锁定 505 个包（498 个注册表校验值，7 个本地或其它来源）。main Cargo 锁定 498 个包（491 个注册表校验值，7 个本地或其它来源） |
| `frontend/src-tauri/Cargo.toml` | 配置 | 515c316584 | 515c316584 | [0283] 核对独立 workspace、锁定依赖、release lto/strip 与 tokio sync。 |
| `frontend/src-tauri/icons/generate.mjs` | 源码 | ba873cd3e8 | ba873cd3e8 | [0284] 检查图标生成器的 PNG CRC、IDAT 与 ICO 头字段布局。 |
| `frontend/src-tauri/icons/icon.ico` | 媒体和压缩包 | ecb1f14ca4 | ecb1f14ca4 | ICO 1 帧，其中 1 个 PNG，帧边界校验通过 |
| `frontend/src-tauri/icons/icon.png` | 媒体和压缩包 | 38c0716961 | 38c0716961 | PNG 64 × 64，解压通过 |
| `frontend/src-tauri/src/accounts.rs` | 源码 | f9e077156f | 80c7f7b741 | [0285] 检查账户命令经 spawn_blocking 委托 AppService 与验证 URI 白名单。。[0286] 比对候选侧保留 LittleSkin 命令与 Arc 状态托管。 |
| `frontend/src-tauri/src/appearance.rs` | 源码 | 9ac819c92d | 9ac819c92d | [0287] 确认外观命令仅转发 AppService，不新建第二状态。 |
| `frontend/src-tauri/src/downloads.rs` | 源码 | — | 3293c57277 | [0288] 检查下载命令的直接快照读取、重试、等待与来源地址打开。 |
| `frontend/src-tauri/src/host_compatibility.rs` | 源码 | 9f465068f5 | 9f465068f5 | [0289] 检查扩展点隔离只由显式参数启用并回读校验。 |
| `frontend/src-tauri/src/instances.rs` | 源码 | ca363f37e4 | c4744882d6 | [0290] 检查实例命令的 blocking 委托、安装请求覆盖与启动参数。。[0291] 比对主侧新增 import_modpack 与 launch 参数删除差异。 |
| `frontend/src-tauri/src/java.rs` | 源码 | — | f1c3bf0415 | [0292] 检查 Java 命令全部转调服务，文件夹定位来自服务解析。 |
| `frontend/src-tauri/src/launch_entry.rs` | 源码 | 25f4e43e99 | 25f4e43e99 | [0293] 检查 --launch-instance 解析唯一性、等待退出与退出码回传。 |
| `frontend/src-tauri/src/lib.rs` | 源码 | 338f360718 | 70fede8719 | [0294] 检查命令注册、关窗收尾 CAS、数据目录与 WebView profile 参数。。[0295] 比对候选缺 install_resource/install_modpack 注册与 Arc 托管。 |
| `frontend/src-tauri/src/local_mods.rs` | 源码 | 1205f6a53e | 0b95c9fc99 | [0296] 检查 Mod 命令、选择器与 reveal 复用列表结果。。[0297] 比对主侧新增 apply_local_mod_update 与状态类型差异。 |
| `frontend/src-tauri/src/main.rs` | 源码 | cec63ff948 | ea0f9a5370 | [0298] 检查子系统属性按 custom-protocol 与 release 启用及错误对话框。。[0299] 比对主侧仅 release 隐藏控制台并简化启动错误文案。 |
| `frontend/src-tauri/src/service.rs` | 源码 | 71220a1a01 | f2de300ef7 | [0300] 检查 job 订阅通道、终态唯一发布与取消注册。。[0301] 比对候选 control_download 与主侧 install_resource、install_modpack。 |
| `frontend/src-tauri/src/startup.rs` | 源码 | 5981188f5b | 5981188f5b | [0302] 检查启动计时只写一次、拒绝相对路径与已存在文件。 |
| `frontend/src-tauri/src/subscriptions.rs` | 源码 | 38b8a63174 | 38b8a63174 | [0303] 检查每窗口订阅替换、取消不回传业务任务与 Guard 清理。 |
| `frontend/src-tauri/src/versions.rs` | 源码 | 6f8a1f360e | f0bb415baa | [0304] 检查路径选择器 COM 生命周期、取消分支与实例目录校验。。[0305] 比对导入过滤器：候选含 zip/json，主侧仅 mrpack。 |
| `frontend/src-tauri/tauri.conf.json` | 配置 | 36e33b43e6 | 36e33b43e6 | [0306] 检查窗口配置、CSP 图片来源与拖放开关。 |
| `frontend/src-tauri/tests/account_verification.rs` | 测试或示例 | 5fb7a35675 | 5fb7a35675 | [0307] 检查官方设备页精确匹配并拒绝近似与带参数 URL。 |

## 版本规划核心和 Rust contract

| 路径 | 类型 | main blob | 候选 blob | 检查记录 |
| --- | --- | --- | --- | --- |
| `crates/ylmcl-contract/Cargo.toml` | 配置 | f281ae1781 | f281ae1781 | [0130] 契约 crate 依赖面：仅 core/download/orchestrator 与 serde，无反向耦合 |
| `crates/ylmcl-contract/src/acquisition.rs` | 源码 | 89e7f0e9af | 6de3547e27 | [0131] 采集 DTO：分类/可安装谓词、分页、预览、目标与失败原因校验及错误码映射。[0132] 采集测试：冻结样例回环、六种可用态、空目录原因、冲突预览与未知枚举拒绝。[0133] 反向 diff：候选较 main 多 ComponentVersionInfo/version_details 字段 |
| `crates/ylmcl-contract/src/appearance.rs` | 源码 | 45f2d5c925 | 45f2d5c925 | [0134] 外观 DTO：目标标签、皮肤模型/来源、可选 PNG 载荷与旧请求默认值 |
| `crates/ylmcl-contract/src/commands.rs` | 源码 | ea0080278c | 6f3bf9331b | [0135] 命令 DTO：安装/启动、作业快照与失败文件、账号/设备码与 LittleSkin 登录形状。[0136] 反向 diff：候选保留 InstallActivity/LittleSkin，main 改用 Microsoft 措辞并删活动类型 |
| `crates/ylmcl-contract/src/instances.rs` | 源码 | 234d34ea61 | d94f65918b | [0137] 实例/会话 DTO：来源、组件、导入阶段、隔离策略、会话终态与可选事实省略。[0138] 反向 diff：候选较 main 多 PackImportUpdate 阶段枚举与 DownloadAction |
| `crates/ylmcl-contract/src/java.rs` | 源码 | — | b2ffbe51aa | [0139] Java 契约：运行时/清单/删除预览/实例状态/发行元数据与安装请求字段 |
| `crates/ylmcl-contract/src/lib.rs` | 源码 | f5535d8d98 | 6f89e11f8f | [0140] 契约 lib：事件分类/序列化、终态门、事件合并器边界、错误码与数据目录选择。[0141] 反向 diff：候选缺 main 的 gc 上报。main 缺 Java/任务/LittleSkin/活动类型 |
| `crates/ylmcl-contract/src/mods.rs` | 源码 | e58756d17f | e58756d17f | [0142] 本地 Mod DTO：行身份、元数据回退、更新应用校验、导出限制与命令名 |
| `crates/ylmcl-contract/src/settings.rs` | 源码 | 09070075a2 | 09070075a2 | [0143] 启动器设置：三族来源偏好映射、下载/显示/辅助默认值与并发/限速校验 |
| `crates/ylmcl-contract/src/tasks.rs` | 源码 | — | 74f154eddb | [0144] 下载任务 DTO：配方标签、URL/校验和的 Debug 隐藏、任务/阶段/尝试快照 |
| `crates/ylmcl-contract/src/versions.rs` | 源码 | 9d636ac633 | b73e56b41d | [0145] 本地版本 DTO：池/分类、扫描状态与命令名、每版本覆盖校验与边界。[0146] 反向 diff：候选多 java_auto 覆盖字段，main 无 Java 版本设置 |
| `crates/ylmcl-core/Cargo.toml` | 配置 | e2226ee237 | e2226ee237 | [0147] core crate 依赖：serde/md5/regex，无额外运行时依赖或越界模块 |
| `crates/ylmcl-core/src/arguments.rs` | 源码 | 72471072de | 72471072de | [0148] 核对占位替换、JVM/游戏参拼装、-Xms/-Xmx 与GC归一顺序 |
| `crates/ylmcl-core/src/context.rs` | 源码 | e7961534f3 | e7961534f3 | [0149] 核对 LaunchProfile 调试脱敏、规则动作求值与 os.version 范围比较 |
| `crates/ylmcl-core/src/error.rs` | 源码 | 00deb034f8 | 00deb034f8 | [0150] 核对单一 PlanError 展示与 ConflictingGc 文案是否覆盖实际冲突 |
| `crates/ylmcl-core/src/install_plan.rs` | 源码 | c32b278f90 | e4096f0279 | [0151] 核对继承合并、库/资源/日志计划、下载去重与 repair 客户端解析。[0152] 核对反向diff：候选 repair 容忍缺失客户端文档，main 强制 UnknownVersion |
| `crates/ylmcl-core/src/isolation.rs` | 源码 | 60a82bf040 | 60a82bf040 | [0153] 核对五档隔离策略解析、未知版本类型拒绝与可写目录启发式 |
| `crates/ylmcl-core/src/launch.rs` | 源码 | 566ef13c2d | 945dfb17cf | [0154] 核对启动计划继承、classpath、ignoreList、compatibleMajors 与原生库。[0155] 核对反向diff：候选多 compatibleMajors、resolve_java_requirement 与 ignoreList |
| `crates/ylmcl-core/src/lib.rs` | 源码 | d23404c5e9 | c953b6b0c9 | [0156] 核对 core 导出面：计划、启动、隔离、modrinth 与值工具无越界。[0157] 核对反向diff：main 缺 resolve_java_requirement 导出 |
| `crates/ylmcl-core/src/libraries.rs` | 源码 | 5bdc250362 | 5bdc250362 | [0158] 核对库URL选择、Maven前缀、原生分类器、合并键与classpath过滤规则 |
| `crates/ylmcl-core/src/modrinth.rs` | 源码 | eeb9bd9cd8 | c0df0b6fa3 | [0159] 核对 mrpack 依赖选择、路径白名单、sha1/下载源与 overrides 前缀。[0160] 核对反向diff：候选 hash_format/hash 对 main 的 sha1/sha512 与校验函数可见性 |
| `crates/ylmcl-core/src/values.rs` | 源码 | caf3fb2124 | caf3fb2124 | [0161] 核对 SafeRelativePath Windows 规则、safe_name 截断与离线 UUID |
| `crates/ylmcl-core/tests/classpath.rs` | 测试或示例 | 87dea30417 | 14992eb07c | [0162] 核对 classpath 集成测试的存在性过滤、不安全路径与 LaunchPlan 构造。[0163] 核对反向diff：候选测试构造包含 compatible_java_majors 字段 |
| `crates/ylmcl-core/tests/install_plan_parity.rs` | 测试或示例 | 9925fb4c0e | 9925fb4c0e | [0164] 核对安装计划金标/parity 测试样例、GC、sidecar 与资源索引覆盖 |
| `crates/ylmcl-core/tests/instance_document.rs` | 测试或示例 | c1ac56df20 | c1ac56df20 | [0165] 核对实例文档按含版本库键合并、参数拼接与 mainClass 缺失报错 |
| `crates/ylmcl-core/tests/launch_plan.rs` | 测试或示例 | 43414fcc92 | 43414fcc92 | [0166] 核对启动金标、隔离只移可写目录、身份缺失与调试脱敏 |
| `crates/ylmcl-core/tests/m3_samples.rs` | 测试或示例 | 3de98f8a9b | 3de98f8a9b | [0167] 核对 M3 样例的 Java/资源索引/参数占位与校验缺口断言 |
| `crates/ylmcl-core/tests/m4_samples.rs` | 测试或示例 | 51aae3ea1f | 51aae3ea1f | [0168] 核对 M4 冻结样例的 Forge/NeoForge 步骤、mrpack 依赖与哈希 |

## 应用层获取与账号身份

| 路径 | 类型 | main blob | 候选 blob | 检查记录 |
| --- | --- | --- | --- | --- |
| `crates/ylmcl-app/src/accounts.rs` | 源码 | adc3ba6307 | adc3ba6307 | [0014] 核对索引租约、generation 校验、reconcile 补标与列表去重。未见新缺陷 |
| `crates/ylmcl-app/src/auth_service.rs` | 源码 | 3dea159bfb | 40bef7d628 | [0017] 核对任务 settle、单飞刷新与 LittleSkin 提交代次。发现代次早退不落终态。[0018] delta：main 拆 MicrosoftAccounts，候选把 LittleSkin 并入 OnlineAccounts |
| `crates/ylmcl-app/src/auth.rs` | 源码 | 4644aada40 | 4644aada40 | [0019] 核对轮询 deadline、refresh 轮换、错误映射与 256KiB 上限。未见新缺陷 |
| `crates/ylmcl-app/src/catalog.rs` | 源码 | 709c596858 | 66ce53e059 | [0020] 核对多源探测、maven 前缀与 decision 投影。发现 NeoForge 1.20.1 前缀错。[0021] delta：候选保留 maven 与 version_details，main 仅 registry |
| `crates/ylmcl-app/src/credentials.rs` | 源码 | 4b71a434db | 4b71a434db | [0022] 核对 DPAPI 封装解封、base64、账户名净化与 16KiB 上限。未见可达问题 |
| `crates/ylmcl-app/src/curseforge.rs` | 源码 | ef4eee2b9a | 2aa29ebd6a | [0023] 核对 key 校验、敏感 header、文件解析与写盘。发现凭据目录未创建。[0024] delta：候选独有 resolve_link_file，main 加 fixture 并删除它 |
| `crates/ylmcl-app/src/curseforge/pack.rs` | 源码 | 5959736518 | 46021f819b | [0025] 核对清单解析、loader 前缀剥离、批量解析与路径去重。未见缺陷。[0026] delta：prepare 改 &Api，PackFile 改 sha1/sha512。确认候选结构 |
| `crates/ylmcl-app/src/export.rs` | 源码 | f0e55fc05f | f0e55fc05f | [0027] 核对流式 ZIP、CRC、条目/总量限制与原子发布。junction 风险待确认 |
| `crates/ylmcl-app/src/littleskin.rs` | 源码 | — | 3503034a51 | [0055] 核对认证/续期、injector 校验与 tools 写盘。发现父目录未创建 |
| `crates/ylmcl-app/src/metadata.rs` | 源码 | 7fe878b523 | 24d631bbcd | [0056] 核对暂停/取消感知抓取、16MiB 上限与校验。ready/paused 语义待确认。[0057] delta：候选保留取消循环与 parse_version_json，main 内联加 fetch_text |
| `crates/ylmcl-app/src/modpack.rs` | 源码 | 759ca4a9a3 | 0886a56895 | [0058] 核对导入计划、覆盖解压、并发下载与失败清理。发现取锁失败遗留实例。[0059] 核对导入测试的服务器隔离、缓存复用与失败清理断言。覆盖较充分。[0060] 对照导入主流程与 job/作用域/暂存清理。0058 已报的取锁失败不重复，未见新增触发。[0061] 核对导入测试与辅助函数差异：候选保留完整客户端、组件与缓存用例，隔离与断言未见新问题 |
| `crates/ylmcl-app/src/modpack/atlauncher.rs` | 源码 | — | c802aef143 | [0062] 检查 ATLauncher 清单解析、CDN 地址、大小写/指纹选择与 Configs.zip。该模块无单测，未见确定触发 |
| `crates/ylmcl-app/src/modpack/client.rs` | 源码 | — | 6bcd9084a8 | [0063] 检查完整客户端根前缀、版本依赖与叶子选择，发现前缀未做安全校验 |
| `crates/ylmcl-app/src/modpack/ftb.rs` | 源码 | — | c971e01921 | [0064] 检查 FTB 目标/文件投影、路径拼接、镜像与 SHA-1 要求，未见确定触发 |
| `crates/ylmcl-app/src/modpack/hmcl.rs` | 源码 | — | 5d75c3d15e | [0065] 检查 HMCL 组件归一、MCBBS 清单/远程引用与 fileApi 约束，未见新触发 |
| `crates/ylmcl-app/src/modpack/packwiz.rs` | 源码 | — | 7050ed3836 | [0066] 检查 packwiz 索引元文件校验、alias/路径归一、可选禁用与 CF 补全，未见确定缺陷 |
| `crates/ylmcl-app/src/modpack/prism.rs` | 源码 | — | 94c7063420 | [0067] 检查 Prism 补丁字段白名单、依赖/冲突检查与替换配置应用，发现 requires/conflicts 门控错误 |
| `crates/ylmcl-app/src/modpack/solder.rs` | 源码 | — | 45b55364dc | [0068] 检查 Solder 组件顺序、Forge 前缀归一与 MD5 校验，未见确定缺陷 |
| `crates/ylmcl-app/src/mods.rs` | 源码 | 509ea76f55 | 2c27c08fae | [0069] 检查 Mod 列表、启停/删除、本地安装与更新检查，发现覆盖先删与串行全版本查询。[0070] 对照 mods.rs 差异：主干去掉 job 下载入口，候选保留 start_download 路由 |
| `crates/ylmcl-app/src/resource_install.rs` | 源码 | 8af37a283e | 1ae57d3890 | [0071] 检查资源安装、依赖/冲突守卫、receipt 发布回滚与容器锁，未见确定触发。[0072] 对照 resource_install 差异：候选保留 job 路由、进度与容器锁，主干直连下载 |
| `crates/ylmcl-app/src/resource_names.rs` | 源码 | 3d2023bd9e | 3d2023bd9e | [0073] 检查中文名与搜索词映射、mcmod 链接投影，未见实际触发问题 |
| `crates/ylmcl-app/src/resource_source.rs` | 源码 | a6f4f3f142 | 6d1d1d6d85 | [0074] 检查 Modrinth 搜索/版本/文件解析、文件名净化与分页，未见确定触发。[0075] 对照 resource_source 差异：候选保留链接版本解析与 SHA-1 十六进制校验 |
| `crates/ylmcl-app/src/source.rs` | 源码 | 0695624ba3 | afcc3376f1 | [0078] 检查版本源解析、安装器缓存与校验、取消/深度限制，未见确定触发。[0079] 对照 source 差异：候选保留下载管理器、字节预算与安装器复校验 |
| `crates/ylmcl-app/src/url_download.rs` | 源码 | — | d96cd31c52 | [0082] 检查链接校验、平台页解析、暂存与 noclobber 提交，未见确定触发 |

## 应用层任务和本地状态

| 路径 | 类型 | main blob | 候选 blob | 检查记录 |
| --- | --- | --- | --- | --- |
| `crates/ylmcl-app/Cargo.toml` | 配置 | 52c701dd11 | a5860957bd | [0012] 候选 app 依赖：核对 tempfile、winreg、zip/crc32fast 是生产还是测试用途。[0013] main 依赖差异：移除 toml/semver/sha2/winreg/zip，tempfile 移入 dev-deps，查残留生产引用 |
| `crates/ylmcl-app/src/acquisition.rs` | 源码 | b3fe8574f7 | b3fe8574f7 | [0015] acquisition 仅映射既有用例并校验目标，检查不启动任务、世界目标未实现边界 |
| `crates/ylmcl-app/src/appearance.rs` | 源码 | 35ea5088bc | 35ea5088bc | [0016] appearance 的 PNG 尺寸/签名校验、2MiB 上限、原子写入与实例/账户显示名解析 |
| `crates/ylmcl-app/src/install_request.rs` | 源码 | 7b72bf16fc | 623b5a6b5c | [0028] create_and_install 去重记录、实例创建/回滚、fingerprint 与 Resume 分支。[0029] main 把 Resume 简化为直接 start_install_for，检查重试路径与记录 job_id 更新 |
| `crates/ylmcl-app/src/install.rs` | 源码 | 3dd9957620 | f7d0a8571d | [0030] install 的 Settings 快照、源解析、隔离决策、两次 plan 与事件合并转发。[0031] main install 差异：reqwest client、侧车解析器、adaptive/origin 并发与下载配置 |
| `crates/ylmcl-app/src/installer.rs` | 源码 | 01adf3f64a | 27afa685bb | [0032] installer 工具库校验、嵌入 jar 回退、Java 探测/租约、暂存发布与产物清单。[0033] main installer 差异：移除嵌入库回退、processor-free 快捷路径和 Java 探测 |
| `crates/ylmcl-app/src/instance_service.rs` | 源码 | cc712eebc1 | 0b49c62cc1 | [0034] instance_service 的创建、本地删除、隔离/配置锁、会话日志尾部读取。[0035] main 仅去掉 set_launcher_settings 后的下载运行时重配置，核对设置生效 |
| `crates/ylmcl-app/src/instances.rs` | 源码 | e94c0ec2d4 | afb56f0e03 | [0036] instances 文档布局、本地注册/删除校验、隔离守卫与 launcher 原子更新。[0037] instances 安装完成记录：重读文档、revision/last_install、resolved_isolation。[0038] main 移除 imported_version/preserves_existing_layout，新增 delete_failed_import |
| `crates/ylmcl-app/src/java_catalog.rs` | 源码 | — | 095fe334b5 | [0039] 解析 Temurin：x64 JRE/JDK 过滤、sha256/URL 校验、按校验和去重与 EA 映射 |
| `crates/ylmcl-app/src/java_install.rs` | 源码 | — | 4a62d6fda1 | [0040] 受管 Java 下载/解压/发布与删除：租约串行、暂存墓碑清理、收据与探测一致性 |
| `crates/ylmcl-app/src/java_probe.rs` | 源码 | — | e2fe2fe963 | [0041] Java 探测子进程：3s 超时、双流 64KiB 限长、版本/架构解析与读线程回收 |
| `crates/ylmcl-app/src/java_process.rs` | 源码 | — | f4769c6407 | [0042] Windows 进程快照识别 java.exe：PID 打开、镜像路径前缀比较与句柄释放 |
| `crates/ylmcl-app/src/java_remove.rs` | 源码 | — | 88afac766b | [0043] 独立 Java 删除：根识别、物理目录/白名单校验、注册卸载、实例预览与租约 |
| `crates/ylmcl-app/src/java_settings.rs` | 源码 | — | 939e12be0c | [0044] 实例 Java：configured_path 优先级、推荐/兼容主版本匹配、保存锁与状态投影 |
| `crates/ylmcl-app/src/java_tests.rs` | 测试或示例 | — | 212bda1b61 | [0045] Java 集成测试：并发发布复用、删除守卫、缓存后重启、损坏/取消覆盖与隔离 |
| `crates/ylmcl-app/src/java_windows.rs` | 源码 | — | 3c7226e310 | [0046] 注册表发现/卸载 Java：JavaSoft 与 Uninstall 枚举、MSI 产品码、安装串解析 |
| `crates/ylmcl-app/src/java.rs` | 源码 | — | 15614036b6 | [0047] Java 清单核心：发现/去重、探测缓存戳、收据路径校验、选择匹配与共享租约 |
| `crates/ylmcl-app/src/job.rs` | 源码 | 462f9b1c98 | 1660373f28 | [0048] Job 取消阶段、终态一次写入、事件合并、失败文件上限与 scope/lease 释放。[0049] main Job 差异：移除 activity/tasks/scope、Completed 变体、pid 作业号 |
| `crates/ylmcl-app/src/launch_settings.rs` | 源码 | f9a8a80af6 | f9a8a80af6 | [0050] launch_settings 内存分配：requested/saved/auto 优先级与系统内存探测 |
| `crates/ylmcl-app/src/launch.rs` | 源码 | d05bfb4d16 | 5fe00515a5 | [0051] launch 命令组装、Java 选择、natives 物化、等待退出与 access token 脱敏。[0052] main launch 差异：discover_java 扫描、架构/主版本解析、兼容版本与 ignore list |
| `crates/ylmcl-app/src/lib.rs` | 源码 | 3042aee68d | 94553eaaf0 | [0053] AppService 安装准入、状态/等待/取消、任务保留、shutdown 与 loader 入口。[0054] main AppService 差异：去 Clone/tasks/download_runtime、保留 4 个完成任务 |
| `crates/ylmcl-app/src/runtime.rs` | 源码 | cdbe0da565 | 2ba4fa28d6 | [0076] runtime 会话作用域、进程观察、session 记录、日志脱敏/截断与 scope 锁。[0077] main runtime 差异：account_type、java 路径优先级、移除 java_mode/lease/布局判定 |
| `crates/ylmcl-app/src/tasks.rs` | 源码 | — | 75744f185e | [0080] tasks 记录持久化、恢复/重试、控制面、下载调度与实例清理 |
| `crates/ylmcl-app/src/transfer.rs` | 源码 | — | 57b058806b | [0081] transfer 任务局部 CancelToken/Job 作用域、checkpoint 与导入进度转发 |
| `crates/ylmcl-app/src/version_pools.rs` | 源码 | 8dea84004e | 5a98e413c8 | [0083] 扫描线程 known/deep 遍历、visited_keys 判重、junction 跳过、注册回调与 root 持久化。。[0084] main 侧移除 registered_paths 并收窄 classify_pool_detailed。核对候选调用者与可见性。 |
| `crates/ylmcl-app/src/version_service.rs` | 源码 | 1bcc2a0b87 | 1bcc2a0b87 | [0085] 扫描入口/registrar 作用域、版本封面读取、managed 删除、版本设置锁与内存预览。 |
| `crates/ylmcl-app/src/version_settings.rs` | 源码 | 1fcca3ca32 | c3cc30dea0 | [0086] 版本设置文档的 digest 文件、schema/instance 校验、锁、封面写入与 overrides 读取。。[0087] main 侧测试样本去掉 java_auto。核对候选结构字段与测试构造一致。 |
| `crates/ylmcl-app/tests/app_service.rs` | 测试或示例 | fbc5b2d787 | 6b72327796 | [0088] app_service 端到端安装/取消/状态/事件容量/实例会话断言，检查假服务器与断言有效性。。[0089] 本地版本、删除、扫描、脚本导出、Mod 行与 ZIP 导出的端到端断言及隔离。。[0090] main 侧删除 durable/pack 测试。检查剩余测试导入、辅助函数与覆盖边界。 |
| `crates/ylmcl-app/tests/auth_flow.rs` | 测试或示例 | 3e710a1d9a | 3e710a1d9a | [0091] auth_flow 假 OAuth 链的轮询、取消、凭据落盘/删除、刷新单飞与关闭竞态。 |
| `crates/ylmcl-app/tests/catalog_source.rs` | 测试或示例 | b51cd372c2 | 6121e4f2f7 | [0092] catalog_source 官方/Fabric/Forge/NeoForge 版本投影、空集、限流与失败分类断言。。[0093] main 侧去掉 Forge/NeoForge Maven 路由与三个测试。核对默认 URL 是否仍被测试触发。 |
| `crates/ylmcl-app/tests/create_install_durability.rs` | 测试或示例 | bcd2cc3617 | bcd2cc3617 | [0094] create_install_durability 用文件阻塞 requests，验证记录写入失败时实例回滚与去重。 |
| `crates/ylmcl-app/tests/local_version_target.rs` | 测试或示例 | be499e7b9d | 878261e183 | [0095] local_version_target 的 PCL 封面、加载器识别、删除保护、隔离目录与本地修复下载。。[0096] main 侧改登录错误文案并去掉 code 断言。核对候选 auth 文案与测试一致性。 |
| `crates/ylmcl-app/tests/resource_install.rs` | 测试或示例 | a5e39dd4f2 | 7315534203 | [0097] resource_install 的资源校验/缓存/回执/依赖/目标目录/在线包并发与取消清理断言。。[0098] main 侧去掉 /slow 路由与两个 durable 测试，改为零超时取消释放 scope 测试。 |
| `crates/ylmcl-app/tests/resource_source.rs` | 测试或示例 | 793df2c6c0 | 793df2c6c0 | [0099] resource_source 搜索、版本分页/loader 过滤、hash/依赖与失败分类的假源断言。 |
| `crates/ylmcl-app/tests/transfer_control.rs` | 测试或示例 | — | bb9072cd3c | [0100] transfer_control 慢源下 pack 暂停/恢复/取消/关窗清理与实例回收的时序断言。 |
| `crates/ylmcl-app/tests/url_download.rs` | 测试或示例 | — | 3acb4bc261 | [0101] url_download 重定向/chunked/校验/暂停/缓存与 Modrinth 页面解析的端到端断言。 |

## 下载、编排和存储

| 路径 | 类型 | main blob | 候选 blob | 检查记录 |
| --- | --- | --- | --- | --- |
| `crates/ylmcl-download/Cargo.toml` | 配置 | 352015e448 | 05b049976f | [0169] 抽查 reqwest/tokio 特性集、httpdate/sha1/hex/thiserror 与 dev-deps 是否服务于候选实际调用。。[0170] 反向 delta 仅见候选侧 httpdate 行。核对候选确将 httpdate 用于 Retry-After 日期解析。 |
| `crates/ylmcl-download/examples/mojang_smoke.rs` | 测试或示例 | fa5ccdf204 | 93f0a51e65 | [0171] 示例构造 DownloadConfig 含 origin_concurrency/adaptive 等候选字段并跑真实 Mojang manifest 下载。。[0172] delta 显示候选保留 origin_concurrency/adaptive 两字段，确认与 candidate 示例结构一致可编译。 |
| `crates/ylmcl-download/src/adaptive.rs` | 源码 | — | 7fe7ca606d | [0173] 审查自适应窗口/min-max 归一、探针增益验证、压力与限速回退、冷却递减及确定性测试。 |
| `crates/ylmcl-download/src/admission.rs` | 源码 | — | 2965321cec | [0174] 审查全局与每源准入计数、票据优先级/公平、permit 收支平衡、采样通知与 adaptive 源限。 |
| `crates/ylmcl-download/src/cache.rs` | 源码 | — | f8638f06cf | [0175] 审查共享 use.lease、blob 排他锁、强/弱哈希别名与复制发布，验证与 GC 协调不越界。 |
| `crates/ylmcl-download/src/error.rs` | 源码 | f28eb27643 | 36ed1601da | [0176] 审查 DownloadError 的可重试/源回退/致命/冷却判定与用户可见冷却文案去 Debug。。[0177] delta 确认候选保留 Redirect/NotDownloadable/ResponseTooLarge 且 manager 引用。main 独有 ManagerClosed。 |
| `crates/ylmcl-download/src/gc.rs` | 源码 | c41be72e46 | cc83c57013 | [0178] 审查 GC 候选后缀识别、闲置/容量淘汰、use.lease+per-sha 锁、别名清理与跨进程测试。。[0179] delta 确认候选含 spawn_blocking、别名清理与 fetch 识别。main 直接内联执行 GC 体。 |
| `crates/ylmcl-download/src/health.rs` | 源码 | 88d61ca37a | 4075864492 | [0180] 审查主机冷却窗口、指数退避、server_deadline、排序权重与采样，核对 origin/host 键一致。。[0181] delta 确认候选用 origin 键+defer+succeeded。main 改 host 键与内联冷却判断（行为差异）。 |
| `crates/ylmcl-download/src/lib.rs` | 源码 | ebc8d25c0c | ab819b37d1 | [0182] 审查 lib 再导出面：adaptive/admission/cache/link 模块与 DownloadRuntime 等是否齐全自洽。。[0183] delta 确认候选导出上述模块，main 移除 adaptive/admission/cache/link 及 DownloadRuntime。 |
| `crates/ylmcl-download/src/link.rs` | 源码 | — | 0b98a19311 | [0184] 审查 link 的 Content-Type/正文 HTML 判定、Content-Disposition 文件名与百分号解码边界。 |
| `crates/ylmcl-download/src/lock.rs` | 源码 | 23aaccd557 | 7277b50f70 | [0185] 审查简单内核租约 try_acquire/acquire_async 轮询间隔、超时与 ZERO 超时语义。。[0186] delta 确认候选为内核租约版。main 增心跳/诊断 .lock/is_locked/lock_holder/acquire。 |
| `crates/ylmcl-download/src/manager.rs` | 源码 | 809fb3dd67 | dc8cd7934c | [0187] 审查传输循环、失败/回退/冷却、part 校验发布、限速切片、小文件缓冲与 link 处理路径。。[0188] 核对元数据原子写入、If-Range 校验、哈希/大小验证及重试头解析边界。[0189] 逐段核对暂停恢复、并发准入、重定向鉴权、续传偏移与小文件缓冲的所有权和竞态。[0190] 查分块写入、双限校验、分片限速、sync/发布与重试退避。关注预分配与清理。 |
| `crates/ylmcl-download/src/mirror.rs` | 源码 | 3a1f2c9bc4 | 3a1f2c9bc4 | [0191] 查 host→BMCLAPI 路径、query 保留、源排序去重与无 SHA-1 短路。看测试覆盖。 |
| `crates/ylmcl-download/src/rate.rs` | 源码 | 2877369dee | 7b20e5368e | [0192] 查令牌桶容量、零速率除零、分片预留与等待计算。测试仅覆盖单分片和低速率。。[0193] 比反向差异：字段 u64→f64、文档改 task-wide。容量/除零语义未变，关注零速率边界。 |
| `crates/ylmcl-download/tests/common/mod.rs` | 测试或示例 | ef4eca8ed2 | aa7dd6fe14 | [0194] 查 mock 的路径命中、Range/206/416、并发峰值、慢体/取消/重定向、临时目录与 Drop 清理及隔离。。[0195] 比差异：main 删 hold-body/redirect/rate-wait/rate-long 及 Notify/redirect_to。查测试同步删改。 |
| `crates/ylmcl-download/tests/download.rs` | 测试或示例 | 05f11db319 | 212ef49502 | [0196] 核对下载测试的并发槽、取消、冷却、限速、缓存别名、重试与隔离断言。[0197] 核对下载测试 delta：外部哈希去重、GC、自适应健康、重定向释放与字节/速度桶的覆盖和隔离。 |
| `crates/ylmcl-download/tests/io_audit.rs` | 测试或示例 | — | cbb7428379 | [0198] 8MiB回环基准：分片、共享节拍、fsync与合并校验，忽略态仅本地使用 |
| `crates/ylmcl-download/tests/pause_resume.rs` | 测试或示例 | — | d59e3cf459 | [0199] 暂停断连后以8192字节前缀续传，核对尝试数、Range与.part长度 |
| `crates/ylmcl-orchestrator/Cargo.toml` | 配置 | b556037f65 | d3ee4e7a25 | [0200] 核对 zip/flate2/tokio 依赖特性是否覆盖解压、子进程与限时等待。[0201] 反向差异仅新增 zip 依赖，确认解压模块是否已改用外部 crate |
| `crates/ylmcl-orchestrator/src/adaptive.rs` | 源码 | 17157f0e89 | — | [0202] 审查 main 护栏：guarded 封顶 128，finalize 丢掉窗口决策 |
| `crates/ylmcl-orchestrator/src/installer_java.rs` | 源码 | 5865e39611 | 5865e39611 | [0203] 审查安装器 Java 选择：显式缺失即报错，候选取首个真实文件，目录拒绝 |
| `crates/ylmcl-orchestrator/src/installer_package.rs` | 源码 | 141c0c5c57 | 141c0c5c57 | [0204] 审查安装器包读取：两入口各限 16MiB，缺失与坏 JSON 均报入口名 |
| `crates/ylmcl-orchestrator/src/installer_run.rs` | 源码 | 3325d180dc | 3325d180dc | [0205] 审查处理器执行：跳过校验、种子复制、退出码、日志截断与产物发布 |
| `crates/ylmcl-orchestrator/src/installer.rs` | 源码 | 82dba9a254 | 3bcd81ad7b | [0206] 审查安装配置解析：仅收 spec 1、占位符按侧展开、输出校验和为字面量。[0207] 对照差异：候选拒绝 spec 0，确认旧版 Forge 是否仍需支持 |
| `crates/ylmcl-orchestrator/src/lib.rs` | 源码 | 09aad47328 | 96dde105b6 | [0208] 审查安装主流程：恢复、清单去重、并发抓取与串行落盘、熔断、重试等待。[0209] 审查 natives 日志与重试跳过，重点核对 had_destination 取值。[0210] 反向差异逐段核对护栏、GC、sidecar、清单、blob 锁与暂存调度的新旧实现 |
| `crates/ylmcl-orchestrator/src/lock.rs` | 源码 | a079c2ca25 | a079c2ca25 | [0211] 检查 InstallLock 的 LockFileEx 加锁、15ms 轮询超时及非 Windows 空实现 |
| `crates/ylmcl-orchestrator/src/natives.rs` | 源码 | 384e68bb2d | 384e68bb2d | [0212] 检查 natives 日志编码、发布覆盖 had_destination、交换与恢复的回滚分支 |
| `crates/ylmcl-orchestrator/src/prefetch.rs` | 源码 | — | b38143b7b6 | [0213] 检查预取上限、取消传播、冷却等待参数与失败结果在暂存阶段的消费 |
| `crates/ylmcl-orchestrator/src/zip.rs` | 源码 | 94e053e92e | eb53adce2c | [0214] 检查 zip 目录边界、声明大小预算、路径安全、解压临时文件与原子替换。[0215] 逆向核对 zip.rs：候选保留 pack 与 find_zip_entry，主内联目录解析 |
| `crates/ylmcl-orchestrator/src/zip/pack.rs` | 源码 | — | 32fa6f010a | [0216] 检查 zip crate 解包的名字映射、预算扣减、符号链接拒绝与直写目标 |
| `crates/ylmcl-orchestrator/tests/install_orchestrator.rs` | 测试或示例 | e265a30b50 | e341a2e1e5 | [0217] 检查夹具、默认预取下 sidecar 零下载断言及受控传输用例的时序隔离。[0218] 检查事务失败、熔断、重试、部分文件与 GC 断言的路径是否真实触发。[0219] 检查 sidecar 并发上界、声明顺序事件及失败和取消时的 join 断言。[0220] 反向核对测试差异：主删除基准与 sidecar 并发测试，确认实现同步下线 |
| `crates/ylmcl-orchestrator/tests/installer_profile.rs` | 测试或示例 | 8f4b453b54 | 8f4b453b54 | [0221] 检查 Forge/NeoForge 冻结 profile 的步骤数、参数种类与版本拒绝断言 |
| `crates/ylmcl-storage/Cargo.toml` | 配置 | c91294ecd0 | 4f03ef911a | [0222] 候选依赖含sha2/md-5，仅file_hash使用。tokio特性与dev依赖核对。[0223] 反向diff确认候选独有sha2/md-5，主分支无多算法哈希依赖 |
| `crates/ylmcl-storage/src/atomic.rs` | 源码 | 99e0da1ae7 | 7fcf9db84f | [0224] 临时名、尺寸/SHA1校验、rename与父目录同步。Windows同步分支为空。[0225] diff：候选新增提交摘要API并返回，主分支仅按需finalize |
| `crates/ylmcl-storage/src/checksum.rs` | 源码 | f066d9f71e | 08bcff7094 | [0226] SHA-1流式/阻塞两实现与64KiB缓冲，职责与install私有哈希重叠。[0227] diff：候选把Integrity::None收紧为仅本地JSON且下载拒绝，与download一致 |
| `crates/ylmcl-storage/src/download.rs` | 源码 | 7ff8f8d496 | 7ff8f8d496 | [0228] 流式写入、空闲超时、取消与提交前SHA1校验。超时错误url实为本地路径 |
| `crates/ylmcl-storage/src/error.rs` | 源码 | 470e68501a | 470e68501a | [0229] 错误枚举覆盖校验/超时/取消。NetworkTimeout的url实为target路径 |
| `crates/ylmcl-storage/src/file_hash.rs` | 源码 | — | ced6f9680b | [0230] 五算法单遍流式哈希并产出sha1，Murmur2因长度种子需两遍读 |
| `crates/ylmcl-storage/src/install.rs` | 源码 | abe3552112 | abe3552112 | [0231] 暂存、备份、applied标记、提交点与恢复。标记不可读时先返回再查备份 |
| `crates/ylmcl-storage/src/json.rs` | 源码 | ebf919ec0a | ebf919ec0a | [0232] JSON事务内存原值+原子替换，提交后回滚clone原字节并删除新文件 |
| `crates/ylmcl-storage/src/lease.rs` | 源码 | 24bdc89cbd | 7a161f7bfe | [0233] 内核租约锁，Windows share_mode(3)禁删除共享，句柄关闭即失效。[0234] diff：候选保留异步获取（spawn_blocking）方法，主分支移除 |
| `crates/ylmcl-storage/src/lib.rs` | 源码 | 60a2433c16 | 8918cebd45 | [0235] 导出两套SHA-1文件入口（checksum与file_hash），职责重叠。[0236] diff：候选新增file_hash模块及导出，主分支无此模块 |
| `crates/ylmcl-storage/tests/atomic_file.rs` | 测试或示例 | e1793f6ea9 | e1793f6ea9 | [0237] 原子提交、校验失败、临时文件、并发写。未断言提交返回摘要 |
| `crates/ylmcl-storage/tests/commit_receipt.rs` | 测试或示例 | 920ad209fa | 920ad209fa | [0238] 提交凭证跨drop存活、恢复清理，同尺寸篡改part被拒且不落目标 |
| `crates/ylmcl-storage/tests/download_file.rs` | 测试或示例 | c2cded6ba3 | c2cded6ba3 | [0239] 成功、校验失败、缺SHA1、超时、取消前后与临时文件清理路径 |
| `crates/ylmcl-storage/tests/install_transaction.rs` | 测试或示例 | 3e9926af9b | 3e9926af9b | [0240] 提交、回滚、恢复、穿越、part校验。未覆盖junction逃逸与跨卷copy |
| `crates/ylmcl-storage/tests/json_transaction.rs` | 测试或示例 | 8dde6e04bc | 8dde6e04bc | [0241] JSON提交、回滚、非法原文件、双提交拒绝与临时文件清空 |
| `crates/ylmcl-storage/tests/lease_process.rs` | 测试或示例 | 63b8923322 | 63b8923322 | [0242] 子进程持租约阻断新持有者，进程死亡释放，锁文件不被删除 |

## 前端测试、脚本、构建、CI 和项目资料

| 路径 | 类型 | main blob | 候选 blob | 检查记录 |
| --- | --- | --- | --- | --- |
| `.gitattributes` | 配置 | 2cbda5a245 | 2cbda5a245 | [0001] 核对属性文件中文本、二进制、归档空白与换行规则是否按路径生效。 |
| `.github/pull_request_template.md` | 现行文档 | 2400eb9a4e | 2400eb9a4e | [0002] 检查 PR 模板要求场景、边界、验证、遗留四段是否覆盖数据与复核。 |
| `.github/workflows/check.yml` | 配置 | f13c626fb5 | f13c626fb5 | [0003] 核对 CI 的 Windows 工具链、四范围检查、并发取消与验收缺口。 |
| `.gitignore` | 配置 | 78df7a90e0 | 78df7a90e0 | [0004] 检查忽略规则是否保护秘密、实例、WebView 与缓存而不误伤样例。 |
| `AGENTS.md` | 现行文档 | e8ac3ed93a | e8ac3ed93a | [0005] 核对工程协议中的主控、子代理、共享状态、验证与清理边界。 |
| `agents/CURRENT.md` | 现行文档 | 445235df83 | 4a3b68f2e7 | [0006] 核对当前交接的产品/候选 SHA、Java 证据、未完项和唯一写入者。。[0007] 比对交接增量中的日期、Java 流程、工件证据与未完成顺序。 |
| `agents/FAILURES.md` | 现行文档 | a4555f4e35 | 490f3bab1b | [0008] 检查失败日志的条件、反例、适用边界和 F16 清理器证据。。[0009] 复核新增 F17–F21 的事实、基线 SHA、证据路径与口径段落位置。 |
| `Cargo.lock` | 依赖锁文件 | 17e1d34c4f | 95919dd1c2 | candidate Cargo 锁定 193 个包（186 个注册表校验值，7 个本地或其它来源）。main Cargo 锁定 176 个包（169 个注册表校验值，7 个本地或其它来源） |
| `Cargo.toml` | 配置 | e0536057b8 | e0536057b8 | [0010] 核对 workspace 成员是否覆盖根 Rust 与独立 Tauri 的分离边界。 |
| `CONTRIBUTING.md` | 现行文档 | 4fd659cb95 | 4fd659cb95 | [0011] 检查贡献指南的验证范围、锁文件、持久格式与真实窗口证据要求。 |
| `docs/ARCHITECTURE.md` | 现行文档 | 4bdf7cfdc4 | 4bdf7cfdc4 | [0243] 核对架构文档的依赖方向、状态所有者、运行锁和日志热点约束。 |
| `docs/CODE-REVIEW-2026-11-16.md` | 现行文档 | 67b55e8b7a | — | [0244] 检查审查文档 A1–A10 的触发证据、优先级与待处理顺序。 |
| `docs/COMPATIBILITY.md` | 现行文档 | f281433596 | f281433596 | [0245] 检查兼容文档对来源、版本图、安装器、Java 与证据边界的约束。 |
| `docs/DEVELOPMENT.md` | 现行文档 | f7f812689b | f7f812689b | [0246] 核对开发文档的构建、Windows 原生、检查范围和清理规则。 |
| `docs/FRONTEND-DESIGN.md` | 现行文档 | 7c6d3c494f | 7c6d3c494f | [0247] 检查前端设计文档对页面职责、虚拟化、WebGL 与 mock 限制的记录。 |
| `docs/FRONTEND-SKINS.md` | 现行文档 | 1ccaeccfea | 1ccaeccfea | [0248] 检查皮肤预览文档的原版参数、交互、权限和未验像素边界。 |
| `docs/GAME-CATALOG-UX.md` | 现行文档 | — | d36beae107 | [0249] 检查游戏目录 UX 文档的组件目录、来源失败和验证限制。 |
| `docs/GIT-WORKFLOW.md` | 现行文档 | e55697ccec | e55697ccec | [0250] 检查 Git 工作流文档的 worktree、精确暂存、保留与推送边界。 |
| `docs/INTERFACES.md` | 现行文档 | 654148f992 | 654148f992 | [0251] 核对接口所有者表与实际 crate/前端入口的职责对应。 |
| `docs/JAVA-MANAGEMENT.md` | 现行文档 | b8facd3168 | 0cd3fc2d05 | [0252] 检查 Java 管理文档的玩家流程、安装器 J3/J5 与验证边界。。[0253] 比对 main 与候选的 Java 页面目标、删除身份和测试边界表述。 |
| `docs/PLAYER-FLOWS.md` | 现行文档 | 369482ed1d | 7d00676506 | [0254] 检查玩家流程文档的分类、安装目标、失败重试与验收条目是否与源码一致。。[0255] 比对 candidate 缺少 2026-11-12 初始模组澄清段，确认文档内容流失。 |
| `docs/ROADMAP.md` | 现行文档 | 37087da586 | 37087da586 | [0256] 核对路线当前主线仅 Java 管理、后续需求与验收分项口径。 |
| `docs/SERVER-SUITE.md` | 现行文档 | eaf48e8c05 | eaf48e8c05 | [0257] 检查服务端套件扩展宿主、验签、备份与 crate 数量陈述。 |
| `fixtures/download-engine/cache-alias-read-self-check.json` | 数据夹具 | — | ba2634511b | 下载测量夹具 字段 product、rustc、cpu、platform、profile、samples |
| `fixtures/download-engine/cross-review-validation.json` | 数据夹具 | — | 22a2edae2f | 下载测量夹具 字段 schema_version、date、purpose、source_head、production_input、production_modified |
| `fixtures/download-engine/d1-budget-cold.json` | 数据夹具 | — | 41f14d9d34 | 下载测量夹具 字段 fixture、samples、summary |
| `fixtures/download-engine/d1-budget-release-self-check.json` | 数据夹具 | — | a57e2defbc | 下载测量夹具 字段 product、rustc、cpu、platform、profile、fixture |
| `fixtures/download-engine/d4-prefetch-cold.json` | 数据夹具 | — | a4188999d1 | 下载测量夹具 字段 fixture、samples、summary |
| `fixtures/download-engine/d4-prefetch-release-self-check.json` | 数据夹具 | — | 97063979bc | 下载测量夹具 字段 product、rustc、cpu、platform、profile、fixture |
| `fixtures/download-engine/d6-body-ranges-release.json` | 数据夹具 | — | 65e9fb679f | 下载测量夹具 字段 bytes、chunk_bytes、fixture、os、pacing_tick_ms、profile |
| `fixtures/download-engine/d6-stage-copy-release.json` | 数据夹具 | — | 53f7e7986b | 下载测量夹具 字段 fixture、os、profile、samples、summary |
| `fixtures/download-engine/d7-native-control-latency.json` | 数据夹具 | — | 5f25211a09 | 下载测量夹具 字段 metric、p50Ms、p95Ms、samples |
| `fixtures/download-engine/full-refactor-ab.json` | 数据夹具 | — | f81da03462 | 下载测量夹具 字段 baseline、candidate、production、date、protocol、binary_sha256 |
| `fixtures/download-engine/opt-acceptance.json` | 数据夹具 | — | cc99b7c335 | 下载测量夹具 字段 product_commit、main_commit、main_updated、main_constraint、checks、vanilla |
| `fixtures/download-engine/opt-public-pack-pairs.json` | 数据夹具 | — | 364fa837d9 | 下载测量夹具 字段 baseline、candidate、final、fixture、source、container_sha1 |
| `fixtures/download-engine/opt-small-files-install-background-load.json` | 数据夹具 | — | 26fc1a1447 | 下载测量夹具 字段 input、fixture、summary、samples、baseline_commit、candidate_commit |
| `fixtures/download-engine/opt-small-files-install-final.json` | 数据夹具 | — | 518f3ab870 | 下载测量夹具 字段 baseline_commit、candidate_commit、fixture、metric、samples、summary |
| `fixtures/download-engine/opt2-acceptance.json` | 数据夹具 | — | d35b1559fd | 下载测量夹具 字段 schema_version、date、acceptance、production_input、implementation_input、baseline_source |
| `fixtures/download-engine/origin-budget-release-self-check.json` | 数据夹具 | — | 454c78042c | 下载测量夹具 字段 product、rustc、cpu、platform、profile、fixture |
| `fixtures/game/assets/virtual/17/.gitkeep` | 空目录标记 | e69de29bb2 | e69de29bb2 | 空目录保留标记 |
| `fixtures/game/assets/virtual/32/.gitkeep` | 空目录标记 | e69de29bb2 | e69de29bb2 | 空目录保留标记 |
| `fixtures/game/assets/virtual/5/.gitkeep` | 空目录标记 | e69de29bb2 | e69de29bb2 | 空目录保留标记 |
| `fixtures/game/assets/virtual/legacy/.gitkeep` | 空目录标记 | e69de29bb2 | e69de29bb2 | 空目录保留标记 |
| `fixtures/game/versions/1.20.1-forge-47.4.10/1.20.1-forge-47.4.10.json` | 数据夹具 | 46d70cd5da | 46d70cd5da | 游戏元数据 字段 _comment_、id、time、releaseTime、type、mainClass |
| `fixtures/game/versions/1.20.1-forge-47.4.10/YLMCL.json` | 数据夹具 | 58038e0281 | 58038e0281 | 游戏元数据 字段 schema、name、mcVersion、loader、loaderVersion、type |
| `fixtures/game/versions/1.20.1/1.20.1.json` | 数据夹具 | 7aca4ecf1f | 7aca4ecf1f | 游戏元数据 字段 arguments、assetIndex、assets、complianceLevel、downloads、id |
| `fixtures/game/versions/26.2-Fabric 0.19.5/26.2-Fabric 0.19.5.json` | 数据夹具 | 20ffffd4f9 | 20ffffd4f9 | 游戏元数据 字段 arguments、assetIndex、assets、complianceLevel、downloads、id |
| `fixtures/game/versions/26.3/26.3.json` | 数据夹具 | 87afe20e00 | 87afe20e00 | 游戏元数据 字段 arguments、assetIndex、assets、complianceLevel、downloads、id |
| `fixtures/game/versions/ATM10/ATM10.json` | 数据夹具 | 20830eb88b | 20830eb88b | 游戏元数据 字段 arguments、assetIndex、assets、complianceLevel、downloads、id |
| `fixtures/game/versions/Fabulously Optimized/Fabulously Optimized.json` | 数据夹具 | 81710a715f | 81710a715f | 游戏元数据 字段 id、inheritsFrom、releaseTime、time、type、mainClass |
| `fixtures/golden/launch-plans.json` | 数据夹具 | 49730e8383 | 49730e8383 | 黄金断言 数组 5 项 |
| `fixtures/home/cache/.gitkeep` | 空目录标记 | e69de29bb2 | e69de29bb2 | 空目录保留标记 |
| `fixtures/m3/fabric-1.20.1-loader-0.20.1.json` | 数据夹具 | c18d7f63a1 | c18d7f63a1 | JSON 夹具 字段 id、inheritsFrom、releaseTime、time、type、mainClass |
| `fixtures/m3/README.md` | 现行文档 | 5a42e32339 | 5a42e32339 | [0258] 核对 m3 夹具来源、离线计划断言与父链 16 份上限说明。 |
| `fixtures/m3/sources.json` | 数据夹具 | 9859481662 | 9859481662 | JSON 夹具 字段 schema、fetched_at、manifest、samples、target_environment |
| `fixtures/m3/support-matrix.json` | 数据夹具 | f370ea4dac | f370ea4dac | JSON 夹具 字段 schema、stage、updated、meaning、combinations |
| `fixtures/m3/vanilla-1.20.1.json` | 数据夹具 | 6e3c2748d2 | 6e3c2748d2 | JSON 夹具 字段 arguments、assetIndex、assets、complianceLevel、downloads、id |
| `fixtures/m3/vanilla-1.21.1.json` | 数据夹具 | 54ba5c4b60 | 54ba5c4b60 | JSON 夹具 字段 arguments、assetIndex、assets、complianceLevel、downloads、id |
| `fixtures/m3/vanilla-1.8.9.json` | 数据夹具 | 81ef7b9362 | 81ef7b9362 | JSON 夹具 字段 assetIndex、assets、complianceLevel、downloads、id、javaVersion |
| `fixtures/m4/fabulously-optimized-5.4.1.mrpack` | 媒体和压缩包 | 6d5baf9ef6 | 6d5baf9ef6 | ZIP 34 项，目录与解压通过，含 overrides/、modrinth.index.json |
| `fixtures/m4/fo-5.4.1-index.json` | 数据夹具 | 7c9b3e4fcd | 7c9b3e4fcd | JSON 夹具 字段 formatVersion、game、versionId、name、summary、files |
| `fixtures/m4/forge-1.20.1-47.2.0/install_profile.json` | 数据夹具 | b706548907 | b706548907 | JSON 夹具 字段 _comment_、spec、profile、version、path、minecraft |
| `fixtures/m4/forge-1.20.1-47.2.0/version.json` | 数据夹具 | aaabd7ee98 | aaabd7ee98 | JSON 夹具 字段 _comment_、id、time、releaseTime、type、mainClass |
| `fixtures/m4/neoforge-1.21.1-21.1.265/install_profile.json` | 数据夹具 | 14c39e2fd8 | 14c39e2fd8 | JSON 夹具 字段 spec、profile、version、icon、minecraft、json |
| `fixtures/m4/neoforge-1.21.1-21.1.265/version.json` | 数据夹具 | f37e383b53 | f37e383b53 | JSON 夹具 字段 id、time、releaseTime、type、mainClass、inheritsFrom |
| `fixtures/m4/README.md` | 现行文档 | 2f5a360a2b | 2f5a360a2b | [0259] 检查 m4 夹具安装器 java、重跑复用、mrpack 导入与未验项记录。 |
| `fixtures/m4/sources.json` | 数据夹具 | d3a1e14c21 | d3a1e14c21 | JSON 夹具 字段 schema、fetched_at、samples、blocked |
| `fixtures/m5/acquisition-samples.json` | 数据夹具 | 5d79fa3ef8 | 5d79fa3ef8 | JSON 夹具 字段 contract_version、catalog、query、query_result、empty_result、file |
| `fixtures/m5/java-probe-fixture.rs` | 源码 | — | c1fee46a39 | [0260] 确认 java 探测夹具只输出伪属性且 java.home 指向构建目录。 |
| `fixtures/m5/launcher-pre-m5.json` | 数据夹具 | 8c59d74951 | 8c59d74951 | JSON 夹具 字段 schema_version、selected_instance_id、isolation_policy |
| `fixtures/m5/README.md` | 现行文档 | be49156ade | be49156ade | [0261] 检查 m5 wire 样本的未知枚举拒斥、分页上限与失败不可伪装空结果。 |
| `fixtures/m5/settings-defaults.json` | 数据夹具 | a16effa748 | a16effa748 | JSON 夹具 字段 sources、download、display、auxiliary |
| `fixtures/m5/settings-full.json` | 数据夹具 | 44161f4d23 | 44161f4d23 | JSON 夹具 字段 sources、download、display、auxiliary |
| `fixtures/pack-auth/curseforge-minimal.zip` | 媒体和压缩包 | — | db673d48f1 | ZIP 3 项，目录与解压通过，含 manifest.json、modlist.html |
| `fixtures/pack-auth/ftb-additions-client.toml` | 数据夹具 | — | a5700c3d0a | 文本夹具 3 行，文件头 #If |
| `fixtures/pack-auth/no-manifest.zip` | 媒体和压缩包 | — | 93a90a80b2 | ZIP 2 项，目录与解压通过，含 README.txt、overrides/config/example.txt |
| `fixtures/pack-auth/README.md` | 现行文档 | — | 33b23503c0 | [0262] 核对 pack-auth ZIP 夹具哈希、本地导入成功与失败不建实例。 |
| `fixtures/README.md` | 现行文档 | db612e316f | db612e316f | [0263] 检查旧启动计划 golden 的来源、场景表与再生成前置条件。 |
| `fixtures/temp/.gitkeep` | 空目录标记 | e69de29bb2 | e69de29bb2 | 空目录保留标记 |
| `frontend/.gitignore` | 配置 | d1e8d55ef1 | d1e8d55ef1 | [0264] 核对前端忽略项覆盖 node_modules、dist、双 target 与 webview。 |
| `frontend/index.html` | 配置 | 93bedf773b | 93bedf773b | [0265] 检查 index.html 入口、语言声明与 #[root] 脚本挂载点。 |
| `frontend/NATIVE-PERFORMANCE.md` | 现行文档 | baa9ef9d5a | baa9ef9d5a | [0266] 检查原生采样文档的源码绑定、计量口径与 incomplete 判定。 |
| `frontend/NATIVE-RUNBOOK.md` | 现行文档 | 90bb51f450 | 90bb51f450 | [0267] 核对原生入口只引用当前开发验证文档，不保留旧环境前提。 |
| `frontend/package.json` | 配置 | d55a5992b5 | d55a5992b5 | [0268] 检查脚本入口、锁定依赖、native 构建模式与引擎版本下限。 |
| `frontend/pnpm-lock.yaml` | 依赖锁文件 | 294ca52814 | 294ca52814 | pnpm importer 的直接依赖与 package.json 一致 |
| `frontend/pnpm-workspace.yaml` | 配置 | 5ed0b5af0d | 5ed0b5af0d | [0269] 确认 pnpm-workspace 仅允许 esbuild 构建脚本。 |
| `frontend/public/minecraft/26.2/ascii-provider.json` | 配置 | 7fe4ea0b36 | 7fe4ea0b36 | [0270] 核对 26.2 位图 provider 的 ascent 7 与 16×16 字符行结构。 |
| `frontend/public/minecraft/26.2/ascii.png` | 媒体和压缩包 | bc6aa5a603 | bc6aa5a603 | PNG 128 × 128，解压通过 |
| `frontend/public/minecraft/26.2/evidence.json` | 配置 | cc5b6a3b0f | cc5b6a3b0f | [0271] 检查 evidence.json 的原版常量、来源方法与背包参数。 |
| `frontend/public/minecraft/alex.png` | 媒体和压缩包 | 99af19334e | 99af19334e | PNG 64 × 64，解压通过 |
| `frontend/public/minecraft/SOURCES.md` | 现行文档 | 6689170481 | 6689170481 | [0272] 核对 Mojang 素材来源、客户端哈希与运行时无网络请求说明。 |
| `frontend/public/minecraft/steve.png` | 媒体和压缩包 | 1607786076 | 1607786076 | PNG 64 × 64，解压通过 |
| `frontend/README.md` | 现行文档 | 588193b5bb | 588193b5bb | [0273] 检查前端 README 的 preview/native 分离与已实现能力范围。 |
| `frontend/scripts/cache-native-deps.py` | 源码 | 38f3956fed | 38f3956fed | [0274] 检查锁文件摘要校验、8 路下载与官方 registry 限制。 |
| `frontend/scripts/candidate-fingerprint.mjs` | 源码 | b5d4ad922f | b5d4ad922f | [0275] 检查生产指纹路径集合、两把锁必需与符号链接拒绝。 |
| `frontend/scripts/extract-vanilla26.py` | 源码 | 6ac35ae8af | 6ac35ae8af | [0276] 核对 jar 哈希、四素材抽取与 --check 的语义比较。 |
| `frontend/scripts/measure-native.mjs` | 源码 | a1190b91ca | a1190b91ca | [0277] 检查单收集器采样、PID 加创建时间校验与 incomplete 结论。 |
| `frontend/scripts/native-metrics.mjs` | 源码 | 41dd401778 | 41dd401778 | [0278] 检查 UI 进程选择仅含 WebView 后代、CPU 差分与内存求和方法。 |
| `frontend/scripts/record-native-cpu.ps1` | 源码 | 339bb9b27c | 339bb9b27c | [0279] 核对 WPR 命名会话、管理员前置与元数据落盘路径。 |
| `frontend/tests/acquisition.browser.mjs` | 测试或示例 | bdf850d8e4 | bdf850d8e4 | [0457] 浏览器样本测试：可用性、冲突文案与版本切换清空选择 |
| `frontend/tests/acquisition.test.ts` | 测试或示例 | caa8004428 | caa8004428 | [0458] 样本解析测试：形状冻结、漂移拒绝、可提交与选择清理 |
| `frontend/tests/authAttemptObserver.test.ts` | 测试或示例 | 5a4aaca101 | 5a4aaca101 | [0459] 鉴权观察者：终态不轮询、中止后不发布迟到响应 |
| `frontend/tests/authStartController.test.ts` | 测试或示例 | 54142201d6 | 54142201d6 | [0460] 鉴权启动控制器：关闭或覆盖时取消迟到的活动尝试 |
| `frontend/tests/desktopGateway.test.ts` | 测试或示例 | 54fa39098f | 54fa39098f | [0461] 桌面网关：错误透传、四命令转发与原生适配器拒绝 |
| `frontend/tests/downloadCenter.test.ts` | 测试或示例 | 491d35e497 | 491d35e497 | [0462] 下载路由：旧链接映射、分类与实例往返解析 |
| `frontend/tests/gateway.test.ts` | 测试或示例 | 0e8a05e06c | 74bed87acf | [0463] 预览网关持久化、快照隔离、写入失败回滚与账号校验用例。[0464] 候选保留错误翻译测试，主分支删除测试并断言原始错误文本 |
| `frontend/tests/instanceDisplay.test.ts` | 测试或示例 | 84961f9b28 | 84961f9b28 | [0465] 实例来源适配器、组件原样、安装态与 Java 主版本的展示投影 |
| `frontend/tests/inventory.test.ts` | 测试或示例 | d72bf7a668 | d72bf7a668 | [0466] 库存姿态按 GUI 像素 atan 曲线，投影像素尺寸不随深度变化 |
| `frontend/tests/jobEventText.test.ts` | 测试或示例 | b7815b5443 | b7815b5443 | [0467] 安装器步骤下标、工具、跳过与产物，及丢弃和失败事件文案 |
| `frontend/tests/native-acquisition.browser.mjs` | 测试或示例 | a56bff7c93 | 70d123e2a2 | [0468] 原生游戏目录确认、草稿重试身份与去重键的浏览器端到端用例。[0469] 主分支改为下拉选择游戏版本与下载导航，删除分组组件操作序 |
| `frontend/tests/native-catalog-error.browser.mjs` | 测试或示例 | 62c4ab5af3 | 1fb83f9c36 | [0470] 目录断网、HTTP503、来源失败三条错误路径与重试区分空态。[0471] 主分支错误用例改用原始消息和下拉选择，弱化来源分组断言 |
| `frontend/tests/native-catalog.browser.mjs` | 测试或示例 | 6c61f8d439 | 498b9377d2 | [0472] 分组目录展开、版本事实、迟到响应抑制与重读组件后禁用下载。[0473] 主分支目录测试移除分组、发布日期与截图，仅保留请求信封 |
| `frontend/tests/native-create.browser.mjs` | 测试或示例 | 761e8f5068 | 761e8f5068 | [0474] 空实例→下载中心→创建实例→既有安装命令的浏览器链路 |
| `frontend/tests/native-java.browser.mjs` | 测试或示例 | — | 15cc15a132 | [0475] Java 库存、删除预览、实例切换、迟到目录与扫描代际隔离 |
| `frontend/tests/native-resource.browser.mjs` | 测试或示例 | 23aef595de | c706142163 | [0476] 五类资源浏览、来源受限、整合包失败重试与已安装资源回执。[0477] 主分支资源测试删除 versions-only 分支，改为顺序执行全部流程 |
| `frontend/tests/native-resource.test.ts` | 测试或示例 | 6d93450649 | 6d93450649 | [0478] 资源网关请求信封，以及来源、项目和版本不匹配的拒绝 |
| `frontend/tests/native-versions.browser.mjs` | 测试或示例 | 0ec344d750 | 0ec344d750 | [0479] 版本池切换、Mod 启停与更新、ZIP 导出和设置持久化 |
| `frontend/tests/nativeAccountsGateway.test.ts` | 测试或示例 | e1605b4677 | dc1ddeaa2f | [0480] 账号网关命令面、LittleSkin 选择 DTO 与后端错误直传。[0481] 候选保留 LittleSkin 命令断言，主分支删除该能力测试 |
| `frontend/tests/nativeAccountStore.test.ts` | 测试或示例 | be3cda0654 | 48b76e8d24 | [0482] 账号存储加载合并、失败保留事实与错误文案投影。[0483] 主分支改为断言原始后端消息，不再校验翻译文案 |
| `frontend/tests/nativeAppearanceStore.test.ts` | 测试或示例 | a32bab9b1c | a32bab9b1c | [0484] 外观按账号隔离迟到响应，皮肤序列化与内置 Alex 资产 |
| `frontend/tests/nativeCatalogGateway.test.ts` | 测试或示例 | c363bb7e6b | c363bb7e6b | [0485] 目录网关命令信封、冻结样本形状与组件可尝试的保守判定 |
| `frontend/tests/nativeDownloadTasks.test.ts` | 测试或示例 | — | 0ed66ca7ed | [0486] 任务观察者初始未知、重启代际、刷新作废旧快照与阶段状态投影 |
| `frontend/tests/nativeInstancesGateway.test.ts` | 测试或示例 | 7f28217fc2 | f5e830daff | [0487] 实例网关创建重命名选择安装、启动账号与隔离字段透传。[0488] 主分支整合包导入改为 import_modpack，并返回实例与文件统计 |
| `frontend/tests/nativeInstanceStore.test.ts` | 测试或示例 | 627fb66586 | d08042f97d | [0489] 实例存储采用服务选择，整合包任务即时返回且失败不追加安装。[0490] 主分支导入后选择实例再启动安装，安装拒绝时仍保留实例 |
| `frontend/tests/nativeMetrics.test.ts` | 测试或示例 | 9cfca4f87f | 9cfca4f87f | [0491] UI 进程树选取、CPU 归一化、PID 复用与生产路径指纹 |
| `frontend/tests/nativeModpackDrop.test.ts` | 测试或示例 | f9321ac343 | 28ea8e4a74 | [0492] 拖放接受 mrpack、zip 与清单 json，拒绝链接、多文件及 rar。[0493] 主分支仅接受 mrpack，拒绝 zip 与其他归档格式 |
| `frontend/tests/nativeRuntimeAccounts.test.ts` | 测试或示例 | 9641658d8f | 9641658d8f | [0494] 账号渲染已选微软、失败禁用启动、空选择保留离线身份 |
| `frontend/tests/nativeTransport.test.ts` | 测试或示例 | 0d8491428c | 0d8491428c | [0495] Job 订阅预中止无回调，通道取消退订与中止后消息抑制 |
| `frontend/tests/skins.test.ts` | 测试或示例 | bba17c0e8f | bba17c0e8f | [0496] 皮肤解析账号纹理、管理目标、URL 模型大小拒绝与 UV 区域 |
| `frontend/tests/statusRefresh.test.ts` | 测试或示例 | 36755d44f9 | 36755d44f9 | [0497] 状态刷新合并、在途仅追加一次、中止清理与失败后重试 |
| `frontend/tests/subscription.test.ts` | 测试或示例 | ebb9cc07e8 | ebb9cc07e8 | [0498] 事件尾有界保留终态，待完成订阅不阻塞取消并响应中止 |
| `frontend/tests/vanilla26.html` | 测试或示例 | 7da7dc4c8d | 7da7dc4c8d | [0499] 26.2 原版对照页的多角度场景与 pagehide 释放 |
| `frontend/tests/vanilla26.test.ts` | 测试或示例 | 3ac5d45ada | 3ac5d45ada | [0500] 铭牌锚点、公告板轴、站立网格与望向光标的 UV 保持 |
| `frontend/tests/virtualizers.html` | 测试或示例 | 85258d6cb1 | 85258d6cb1 | [0501] 万条实例虚拟列表与虚拟网格的人工渲染验证页 |
| `frontend/tests/window.test.ts` | 测试或示例 | 300732ef85 | 300732ef85 | [0502] exit 模式不注册 SDK 关闭拦截，不获取窗口元数据 |
| `frontend/tsconfig.json` | 配置 | a1d8b94ec2 | a1d8b94ec2 | [0503] 检查严格 TS、noUnused、bundler 解析与 include 范围。 |
| `frontend/vite.config.ts` | 源码 | 28f94b66f4 | 28f94b66f4 | [0504] 检查 native 模式常量注入、构建目标与固定端口。 |
| `README.md` | 现行文档 | b95394ab23 | b95394ab23 | [0505] 核对 README 的七 crate、已实现与未实现证据声明。 |
| `scripts/brief.mjs` | 源码 | 2efc134bf7 | 2efc134bf7 | [0506] 检查主仓识别、唯一交接读取与脏状态输出。 |
| `scripts/brief.test.mjs` | 测试或示例 | 75fef16fdc | 75fef16fdc | [0507] 检查链接树读主仓交接、脏标记与工作树标记测试。 |
| `scripts/check-context.mjs` | 源码 | 78ba48cc06 | 78ba48cc06 | [0508] 检查导航链接与锚点、归档字节及路径越界校验。 |
| `scripts/check-context.test.mjs` | 测试或示例 | cd57b2f3ef | cd57b2f3ef | [0509] 检查缺失目标、旧锚点与改动归档三个失败用例。 |
| `scripts/check.mjs` | 源码 | 3cd03c95f7 | 3cd03c95f7 | [0510] 检查各范围命令、仅 pnpm 走 shell 与未知范围拒绝。 |
| `scripts/check.test.mjs` | 测试或示例 | b6a8ba84a5 | b6a8ba84a5 | [0511] 检查 all 覆盖双 workspace、--locked 要求与 plan 模式。 |
| `scripts/download-engine/build-cross-review-validation.ps1` | 源码 | — | 0f0f7c657b | [0512] 独立审查包：路径依赖、复制lock、--locked离线构建与产物复制 |
| `scripts/download-engine/cache-read-audit.rs` | 源码 | — | 6d5c67e6c0 | [0513] 16MiB诊断对比Sha512单遍带sha1与二次哈希的耗时和逻辑读量 |
| `scripts/download-engine/compare-engine-acceptance.mjs` | 源码 | — | c0077b6b80 | [0514] 双二进制AB/BA配对、网络封顶断言与分位摘要。证据直写非原子 |
| `scripts/download-engine/compare-install-throughput.mjs` | 源码 | — | f1a4455abd | [0515] 512文件安装吞吐20轮配对，字节数与files断言，增量写证据 |
| `scripts/download-engine/cross-review-queue-probe.rs` | 源码 | — | 5f4e9e22dd | [0516] 真实sample()驱动队列探针，统计轮询与进程CPU，Windows取时 |
| `scripts/download-engine/cross-review-validation.rs` | 源码 | — | 0994c964f5 | [0517] 组合生产模块与测试辅助，跑网络/边车/清单套件并按内容断言 |
| `scripts/download-engine/full-refactor-ab.rs` | 源码 | — | 31b9b7fdca | [0518] 核对三场景请求/字节断言与 inventory 仅预置正确文件的跳过覆盖 |
| `scripts/download-engine/install-throughput-audit.rs` | 源码 | — | eda0a30771 | [0519] 核对 512 文件吞吐的下载计数、内容落盘、事务残留与并发配置 |
| `scripts/download-engine/native-task-smoke.mjs` | 源码 | — | 9ee07f7937 | [0520] 核对 CDP 接入、任务生命周期、并发隔离与 finally 清理风险 |
| `scripts/download-engine/run-cache-read-audit.ps1` | 源码 | — | 47e185f1e4 | [0521] 核对手工 rustc 链接的 rlib 选取、依赖定位与退出码传播 |
| `scripts/download-engine/run-cross-review-validation.ps1` | 源码 | — | 29f3b26a61 | [0522] 核对四套件批量运行的环境临时目录隔离、两路重定向与失败传播 |
| `scripts/download-engine/run-install-throughput-audit.ps1` | 源码 | — | e5c784c502 | [0523] 核对独立 Cargo 包生成、离线构建、助手注入与执行退出码 |
| `scripts/git-doctor.mjs` | 源码 | aabad20820 | aabad20820 | [0524] 检查只读诊断、路径黑名单、大小写冲突且不回声 diff。 |
| `scripts/git-doctor.test.mjs` | 测试或示例 | bd9b9107c1 | bd9b9107c1 | [0525] 检查临时仓库中引用、索引与工作树不被诊断修改。 |
| `scripts/git-hooks/pre-commit` | 源码 | aad0f208b0 | aad0f208b0 | [0526] 确认 pre-commit 只跑暂存只读检查。 |
| `scripts/stage-native.ps1` | 源码 | 8de5f142f0 | 8de5f142f0 | [0527] 检查目标在仓库外、RID 判定、CreateNew 与哈希复核。 |
| `scripts/stage-native.test.ps1` | 测试或示例 | dabd414d2e | dabd414d2e | [0528] 检查幂等、拒绝工作区目标与已改工件不被覆盖。 |
| `scripts/windows-integrity.cs` | 源码 | 359e41cef1 | 359e41cef1 | [0529] 检查安全描述符 SACL/ACE 偏移与令牌完整性读取。 |
| `scripts/workspace-hygiene.mjs` | 源码 | 86d0377be2 | 86d0377be2 | [0530] 检查工件白名单、自定义 target 仅 debug/release 与干净链接树条件。 |
| `scripts/workspace-hygiene.test.mjs` | 测试或示例 | 191245812e | 191245812e | [0531] 检查 junction 拒绝、邻接证据保留与主树不清理。 |
