# M1-1 传输接合切片

表达类型：修改、验证、交接。

状态：implemented，原生失败/迟订阅及标题栏退出已验证；M1-1 整体验收未完成。W-037 为传输实现记录，本次证据见本人 NOTES 最新条目。

接口：subscribe_job增加subscriptionId（窗口内单调递增传输代号），unsubscribe_job只释放订阅，不取消业务任务。前端和壳需成对重建；业务四命令/JobEventDto不变。

资源：每窗口一个活动订阅；显式退订、替换、窗口销毁唤醒等待；提前退订水位阻止迟到注册；页面只保留最近200条展示事件。

终态：广播接收先建立，随后验证job并同时等待既有AppService.wait，迟订阅从服务真实结果结束。流结束/断开后页面重读status；不由丢弃计数推断业务成功或精确进度。

证据：
- frontend/src/components/NativeConnection.tsx:70：显式重新订阅/停止监听；新订阅清空旧展示，旧回调不能覆盖当前任务。
- frontend/src/components/NativeConnection.tsx:260：结束原因及失败文件直接展示后端快照，不从事件采样重建。
- frontend/src/lib/tauriGateway.ts:17：复用 JobOutcomeDto；映射 contract 新增可选 outcome/failed_files/failed_files_dropped/reason。
- frontend/src/window.ts:7：exit 不注册关闭拦截；minimize 才拦截并最小化。
- frontend/tests/window.test.ts:5：回归保护 exit 不获取窗口/注册 SDK 关闭监听。
- frontend/src/lib/tauriGateway.ts:95
- frontend/src-tauri/src/service.rs:50
- frontend/src-tauri/src/subscriptions.rs:18
- frontend/src/lib/eventTail.ts:1

验证：
- 本次 pnpm test：42 passed / 0 failed / 0 skipped；显式 VITE_GATEWAY_MODE=native 的 pnpm run build：exit0。
- cargo build --manifest-path src-tauri/Cargo.toml --release --features custom-protocol --offline --locked：exit0（3m24s），未修改业务 crate 或锁文件。
- 最新产物 SHA256：12B8F63CE176FF9DF0B1800F8227B577A0928F888ECF1FB4CF3AEBF997E22C04。复制到 frontend/test-results/m1-1-close-fixed/ 以独立 data-rust/WebView 目录运行。
- 最新真实窗口 PID65156：点击标题栏叉号后进程退出，exit0；无需任务管理器。系统菜单关闭复测被物理 Escape 中断，未宣布通过。
- 关闭修复前的同轮 release：真实 job-1793346014228-0 从 running 到 failed，原因 version 0.0-native-subscription-smoke is not in the manifest；完成后重新订阅只显示一条失败终态并结束。未知 job 订阅报告 unknown job，操作恢复可用。截图 native-subscription-acceptance.png 位于本机 Codex visualizations/2026/10/29/01a1862b-cd87-7633-84fc-8af46d63c4be/。
- 上一切片原生壳 lib 测试2/0/0及 preview 构建 exit0 是 W-037 证据，本次未重复执行；根 workspace 测试未由本人运行。

关闭故障：@tauri-apps/api/window.js:2028 的 onCloseRequested 拦截默认关闭后调用 destroy；当前能力只允许 close。exit 无需监听，恢复原生默认路径即可，不扩大 destroy 权限。

结构自检：React → Gateway → 薄壳 → AppService 方向不变；业务事实归 AppService，窗口注册表持有订阅，页面仅保存200条展示；没有新增安装规则、持久化协议或第二套业务状态计算。

未验收：运行中取消受理（两次请求均返回未受理已结束任务）、停止监听/重连与洪峰组合、系统菜单关闭、成功GUI安装。后端新增权威快照已接映射，但不据此由本人关闭 A04；A01/A05 的修复提交仍需质量复核。实例持久化 DTO 未交付，不自行定义。后续沿 ROADMAP §7，在安全门禁通过后补真实安装及取消证据，再接已交付的实例服务。
