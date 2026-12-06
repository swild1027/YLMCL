# 长桥与 GPUI 应用层：源码、PR 和复现对照

精读时分清**公开源码、上游提案、已进入锁定版本、项目实测**。先读实际应用和机制所在代码，再用 PR 的修正和回归试验解释边界；论坛用于找实战样本，不把帖子的测量外推给 YLMCL。此处记录有代码决定或下一项验证用途的读法。

## 谁维护哪一层

[李华顺公开资料](https://huacnlee.github.io/zh/)将职务写作 Longbridge Technical VP，并标明是 GPUI Kit 作者。长桥的[发布说明](https://github.com/longbridge/gpui-kit/blob/main/CONTRIBUTING.md)解释了 `gpui-pre`：它由长桥发布并与 Kit 钉在一起，跟踪 Zed 上游，而非一个自行演进的独立 GPUI 分支。[0.3.15 的包页](https://docs.rs/crate/gpui-pre/0.3.15)给出上游快照 `a36d485`。[GPUI Fast](https://github.com/longbridge/gpui-fast)则是长桥独立维护的后端和布局保留实验。YLMCL 实查的默认依赖是 Kit 0.12.0 → Pre 0.3.15；Fast 有锁项和独立试编，不代表已作为默认后端运行。

## 读到了什么，怎样用在项目里

| 精读路径 | 核实的机制或反例 | YLMCL 的处理 |
| --- | --- | --- |
| [Kit #2896 讨论](https://github.com/longbridge/gpui-kit/discussions/2896) → [Longbridge Lite 行情表源码（固定提交）](https://github.com/longbridge/longbridge-lite/blob/edd35e1b49e58b4e97dc876cee25c76ed21b5a8c/app/main.js#L4399-L4423) | 行情行在布局期间构造；持久点击注册留在列表上，派发的是标的键，不是会因筛选或排序变化的行号。这个约束不是禁止 Rust 临时元素挂正常事件，而是禁止借逐帧渲染不断注册持久监听。 | 实例选择以 ID 为准；材料证据清单使用固定高可见行，稳定的展开/复制动作由列表实体持有。平台请求只认来源、项目和具体文件 ID；不从展示名或当前选中行号推断。 |
| [Kit #3553](https://github.com/longbridge/gpui-kit/issues/3553) → [#3603](https://github.com/longbridge/gpui-kit/pull/3603) → 锁定 `gpui-component-0.12.0/src/root.rs` 与 `dialog/dialog.rs`；另读 [#3453 说明](https://github.com/longbridge/gpui-kit/pull/3453) / [diff](https://github.com/longbridge/gpui-kit/pull/3453/files) | 透明度退场不等于仍可交互：锁定版对启用了退出过渡的对话框保留退出中的视觉，交互生命周期与焦点链分开。锁定源码的延迟恢复检查打开数量和焦点是否为空；#3453 还提出给延迟恢复独立身份，不能把该提案当作本机已验证修复。 | 新资料弹窗使用现成 Root/对话框与减少动态设置，不再另挂一层延迟还焦或手写整窗计时。正常进入/退出与短时间交叠、菜单到弹窗、真实读屏继续分别验证。 |
| [GPUI Fast #48](https://github.com/longbridge/gpui-fast/pull/48)、[#55 复现](https://github.com/longbridge/gpui-fast/pull/55) / [diff](https://github.com/longbridge/gpui-fast/pull/55/files) | Allsum 的长对话滚动暴露了合成跑分没覆盖的依赖记录和移出再复入问题：一条消息的子视图被重新布局，不应把行节点的保留资格清掉。#48 还明确全窗口 `refresh()` 无法缩小到单实体；主题/外部状态真正换了才应需要这个范围。 | 新查看、预览与修复状态只通知本实体，确认施工才交给既有任务或事务服务。以后 Fast 的同轨迹对照要分别跑滚轮、快速反向、拖动滚动条、控件焦点和无障碍，不搬 Allsum 的百分比，不为性能关无障碍。当前不上 Fast。 |
| [Native Shell 的 GPUI 宿主说明](https://github.com/longbridge/nsh/blob/main/website/docs/gpui.md) 与 [NSH Showcases 的公开应用入口](https://github.com/longbridge/nsh-showcases) | 单个 `AppView` 是一个独立的嵌入实体，应用入口与原生宿主交互是分开的；Showcases 可作为公开应用的找源码入口，但展示截图不是实现依据。 | 这轮借鉴宿主与子视图状态的边界；不引入 NSH、TSX 或额外运行时来替换 Rust GPUI 壳。 |
| [社区启动器 Irori 的下载队列源码](https://github.com/irori-app/irori/blob/main/crates/services/src/downloads.rs) 和 [流程图](https://github.com/irori-app/irori/blob/main/docs/GRAPHS.md#4-download-install-update-and-safe-deletion-pipeline)，样本来自[社区发布帖](https://www.reddit.com/r/madeinrust/comments/1yaxaor/irori_a_crossplatform_game_launcher_built_in_rust/) | 下载、安装和状态持久化是服务职责，独立于当前屏幕；项目的存储、删除守卫和各下载器有不同所有者。 | 并排安装只提交现有 YLMCL 持久任务；关闭确认界面或切页不是取消任务。没有引入 Irori 服务实现、第三方代码或首次测试额外公网依赖。 |

近期也看了 [Jason Lee 的 Cargo 分支](https://github.com/huacnlee/cargo)对工作树共享构建缓存和容量边界的取舍；这属于开发周转，不是运行时性能，不据其自测换掉本工程锁定工具链。以后对标不仅看 Zed：长桥组件及真实项目是主线，另找与当前子问题相符的社区应用或框架作对照。

## 两项可复用的复验思路

- **非侵入真窗不是隐藏窗口。** 精读 NSH 固定提交 `720e23d` 的[测试宿主入口](https://github.com/longbridge/nsh/blob/720e23db6caaad36637b1c9a6a3f1caa8a21e8ab/crates/gpui/nsh-gpui-host/src/lib.rs)、[窗口逻辑](https://github.com/longbridge/nsh/blob/720e23db6caaad36637b1c9a6a3f1caa8a21e8ab/crates/gpui/nsh-platform-gpui/src/window.rs#L483-L557)和 [Windows 显示调用](https://github.com/longbridge/nsh/blob/720e23db6caaad36637b1c9a6a3f1caa8a21e8ab/crates/gpui/nsh-platform-gpui/src/window/native.rs#L575-L601)：绘制所需的可见窗、不激活宿主、测试焦点和系统键盘是分别管理的。另有[主线程提交队列](https://github.com/longbridge/nsh/blob/720e23db6caaad36637b1c9a6a3f1caa8a21e8ab/crates/gpui/nsh-platform-gpui/src/rt.rs#L25-L64)，突发更新集中提交，只通知变化的视图。这是本项目将来做按窗口捕获的参考，不是已移植能力；可见且不激活仍可能盖住别的画面，不能据此在玩家游戏时自行开窗。继续按[桌面验证分层](UI-VERIFICATION.md)执行。
- **Fast 的 Windows 旧失败先把加载问题和速度分开。** 离线用 `dumpbin` 对比旧 `native-fast-experiment.exe` 与 Pre 的 `native-launch-and-zip.exe`：直接导入符号集合为 510 / 511，Fast 独有 `user32.dll!IsWindow`，本机系统 DLL 确有该导出。两份产物不是同源码构建，且直接导入表不是加载器轨迹；这一步未定位 `0xC0000139`，不排除实际选到不同 DLL、依赖链或运行时装载。仍不切默认。原始导入列表与差异保存在本机 `player-maintenance/` 下，没有重开测试窗口。
