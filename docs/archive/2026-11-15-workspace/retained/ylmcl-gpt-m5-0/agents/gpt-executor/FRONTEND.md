# gpt-executor · 前端实现说明

> 当前原生接线与验收以末尾2026-10-30更新为准；前文保留前一阶段边界，不能据其旧状态判定当前原生尚未编译。

这是另外三位agent可复核的工程边界与入口，不是业务IPC契约或指挥卡。用户选定 **Java 26.2** 作为人物/名牌基准；资源与参数已核对，严格原版逐像素一致性尚未验收。

## 范围与数据流

frontend/是React 19 + TypeScript + Vite应用；frontend/src-tauri/为独立Cargo workspace，本轮未改现有Rust业务crate。七个主页面、六种群系明暗主题、实例与任务操作、账号切换和皮肤预览使用本地mock。

```text
UI → store.ts → LauncherGateway → gateway.ts（本地mock）
Account.skin → resolveSkin → 小人物 / 放大预览 / 正脸头像
PNG → readSkinFile → store.updateAccountSkin → gateway原子持久化
账号类型 → skinManagementTarget → skinNavigation → 官方Tauri插件
```

W-015已记录第16轮契约v1交付及其审查。本轮按用户当前范围完成独立前端，不把UI展示类型当作IPC DTO，未接真实安装、认证、下载、启动。原生窗口及用户点击的皮肤目录/网站跳转属于壳能力，不注册自造业务command。

## 文件与单一职责

| 位置（均在frontend/下） | 职责 |
| --- | --- |
| src/App.tsx | 路由、窗口框架和延迟对话框组合 |
| src/lib/types.ts | UI展示模型及Gateway端口，含Account.skin |
| src/lib/gateway.ts | mock验证、原子提交、持久化的唯一写入入口 |
| src/lib/store.ts | useSyncExternalStore快照、初始化合并、刷新动作 |
| src/lib/skins.ts | 皮肤来源、PNG规范化、UV和提供方目标的唯一规则来源 |
| src/lib/skinNavigation.ts | 将皮肤目录/URL交给原生API，不认证或扫描磁盘 |
| src/lib/vanilla26/profile.ts | 26.2世界尺寸、名牌/字体参数 |
| src/lib/vanilla26/geometry.ts | 经典/纤细网格和贴图坐标 |
| src/lib/vanilla26/math.ts | 相机、旋转、投影矩阵 |
| src/lib/vanilla26/font.ts | 26.2位图字形、advance和世界空间名牌 |
| src/lib/vanilla26/gl.ts、scene.ts | WebGL 2着色器、纹理、深度及按需绘制生命周期 |
| src/components/PlayerModel.tsx | 同一渲染器的React生命周期及鼠标跟随 |
| src/components/PlayerPreviewDialog.tsx | 360°拖拽、方向键/按钮、复位与外层切换 |
| src/components/SkinAvatar.tsx | 同张纹理的正脸和帽层裁剪 |
| src/components/SkinChangePanel.tsx | 预览和各账号共用的更换入口 |
| src/components/AccountDialog.tsx | 多账号新增、切换、移除及各自皮肤入口 |
| src/components/VirtualList.tsx、VirtualGrid.tsx | 列表/大网格可见窗口计算 |
| src/pages/ | 七个页面的展示与动作组合 |

## 人物、名牌与性能

旧CSS 3D和DOM名牌已移除；人物与名牌共用一套三维相机和深度缓冲。玩家scale=.9375、模型平移1.501f；名牌attachment=1.8f+.5，不跟随mesh scale。使用26.2默认位图字体、.025f字形尺度、站立不透明可见层、无文字阴影；来源为public/minecraft/26.2/evidence.json。距离由世界坐标和透视计算。

没有Three.js等三维运行库；WebGL 2只在皮肤/视角/尺寸变更时绘制，RAF合并指针事件。小人物无空闲循环，减少动态效果/窄屏/打开对话框时暂停跟随。关闭预览释放纹理、缓冲、program、RAF与观察器。字体解析Promise共享缓存，各场景持有自己的GPU纹理。正式原生内存/CPU尚未测量。

皮肤绑定type/name/serverUrl；更新非当前账号不会切换它，失败保持整份旧状态。PNG仅存前端mock，不上传。离线目录为`$DATA/YLMCL-rust/skins/offline/<name>`；LittleSkin保留账号站点基路径后进入/user/closet；微软进入官方Java皮肤页。未配置皮肤默认26.2 Steve，在线未同步明确提示。

## 验证与未决事实

- pnpm test：36 passed / 0 failed / 0 skipped；pnpm run build：exit 0。
- python scripts/extract-vanilla26.py <client.jar> --check：4 assets verified；client SHA-1为2dc72797acbc1b63fc16a11c4ac393605f453754。
- /tests/vanilla26.html是六角度固定相机对照入口；单元测试检查billboard和网格世界尺寸，不代替原版截图。
- 先前10,000项虚拟化和响应式证据位于docs/FRONTEND-DESIGN.md；本轮细节位于docs/FRONTEND-SKINS.md。

unverified：同相机同光照的Minecraft 26.2逐像素对照、原生壳编译/文件夹实机跳转、release CPU/内存。当前固定明亮环境，无世界光照贴图/雾/披风/资源包，ASCII玩家名外未加载完整Unicode字库；真实认证、纹理同步和游戏内应用尚未连接。

原生检查实况：cargo check --offline因本机无tauri缓存退出1；联网两次仍停在索引更新后中止，独立请求https://index.crates.io/ta/ur/tauri在10秒超时（curl exit28）。没有得到原生编译结果，不属于源码编译通过。Tauri info确认MSVC/WebView2/Rust环境可用；Rust格式检查exit0。

结构自检：耦合为UI → store → mock、皮肤目标 → OS；三维层仅接名字/纹理/视角，不访问账号存储或认证。头像、模型、列表不各自猜测皮肤来源；更换入口共享、26.2参数集中，未引入第二套名牌规则。

## 2026-10-30 · 原生基线与四命令接通更新

- 表达类型：修改、验证；状态：release与真实任务状态已验证，完整业务页面未组装。
- 内容：已有前端基线提交15f32a9。runtimeGateway.ts:4显式选择preview/native，移除页面对预览单例的旁路引用；NativeConnection.tsx:32只展示服务响应。src-tauri/src/service.rs:10起四个固定command直接调用AppService，不启动CLI、不复制安装策略。启动/授权/服务端页面未接。
- 工程影响：原生workspace现依赖ylmcl-app和ylmcl-contract，但本轮没有修改业务crate或根Cargo.toml；根Rust变更来自其他工作。原有七页、主题和人物保留在显式preview；native没有用演示实例补齐缺失服务。
- 依据：39 passed/0 failed/0 skipped；native生产构建exit0；原生release离线锁定构建exit0；实际窗口读取921个版本，真实job-1793337240564-0由running到failed，cancel未伪称取消成功。截图native-real-task.png与命令见frontend/NATIVE-RUNBOOK.md。
- 结构自检：耦合为React传输端口→四个Tauri薄命令→AppService；业务状态归服务，页面仅持有返回快照。预览数据与真实端口分开，模式无自动回退。没有安装器、队列或任意命令执行的第二套实现。
- 未决：Channel事件流、真实实例/账号/设置仓库、运行中取消受理及完整GUI安装均未验收。默认WebView目录在受限执行器中拒绝访问，本轮用显式绝对目录；debug栈溢出未收口。GamePP故障模块已由Windows日志证实，用户授权退出后release验收通过，未修复叠加层兼容性。
