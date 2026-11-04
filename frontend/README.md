# YLMCL 桌面前端

React + TypeScript + Vite，配套独立 Tauri workspace。native 已接 AppService 的实例、配置、安装/取消/Channel、启动、会话和日志；preview 保留演示。当前本机离线闭环与验证边界见 [M1 集成记录](../docs/archive/M1-INTEGRATION-2026-10-30.md)，内部职责见 [架构入口](../docs/ARCHITECTURE.md)。

## 运行

在本目录执行，需要 Node.js 22.12+：

```powershell
pnpm install --frozen-lockfile
pnpm dev
```

浏览器打开 `http://127.0.0.1:1420`。本地预览无需 Rust 和 WebView2。

仓库提供 `pnpm-lock.yaml`，也可以用 `pnpm install --frozen-lockfile` / `pnpm dev` 复现锁定依赖。

```powershell
pnpm test
pnpm run build
pnpm run preview
```

生产静态预览地址为 `http://127.0.0.1:1421`。

原生开发窗口还需要 Rust stable、MSVC C++ Build Tools、Windows SDK、Microsoft Edge WebView2 Runtime，首次构建需要访问 crates.io：

```powershell
pnpm native:dev
```

构建独立可执行文件：

```powershell
pnpm native:build
```

`src-tauri` 使用独立 Cargo workspace，不改变现有 Rust 业务 crate 的依赖图。`bundle.active` 当前为 `false`，没有安装器或发布渠道配置；原生编译与真机窗口验收结果以当轮实际验证记录为准。

## preview 行为

- 实例配置、收藏、玩家资料与设置保存在浏览器/WebView 的本地演示存储；不访问真实 Minecraft 数据目录。
- 森林、樱花、沙丘、雪原、下界、末地六种群系主题，可搭配深色/浅色/跟随系统。设置页修改后保存即可应用。
- 左下完整人物会像游戏背包界面一样朝鼠标转动，名牌显示在头顶；多账号管理支持添加、切换和移除演示玩家。
- 点击人物现在先打开可旋转的皮肤预览，预览内和原账号入口都能进入账号管理。账号头像和人物读取同一张皮肤；详见 `../docs/FRONTEND-SKINS.md`。严格的原版各角度视觉一致性尚未验收。
- 启动、下载、导入导出、扫描 Java、备份、还原和诊断为显式 mock 流程，反馈会注明“模拟”。在线账户不会认证身份或保存令牌。
- Java 页的运行环境、工具页的备份、回收站与日志均为明确标记的示例。本机路径输入只用作表单数据，不验证实际文件。
- 在 Tauri 中，标题栏拖动、最小化、最大化和关闭调用真实窗口 API；在浏览器中只显示预览窗口外观。
- 关闭策略中的“最小化”指最小化到任务栏，此轮未实现托盘。

## 性能方案

- 次级页面使用 `React.lazy` / `Suspense`，按访问加载 JS/CSS；不预热全部页面。
- 长列表采用固定行高虚拟窗口，只渲染视口与少量缓冲行；搜索与筛选在前端 view model 上进行。
- 实例超过 36 个时，网格视图也按可见行虚拟化；普通网格使用 `content-visibility`，避免不可见卡片参与布局与绘制。
- 加载状态沿用最终布局的骨架，不使用持续渐变动画。
- 静态地形插画、系统字体和按需图标，无远程字体、视频背景、全屏模糊或常驻画布渲染循环。
- 人物和铭牌使用共用相机/深度的轻量 WebGL 2 渲染器，资源和参数以 Java 26.2 为基准；无三维运行库。变更才合并 RAF 绘制，空闲没有循环；手机布局、减少动态效果或对话框打开时暂停小人物跟随。
- 状态通过外部 store 订阅，没有业务轮询定时器。运行环境和日志只由用户动作触发 mock。
- 动效以短时颜色/透明度过渡为主，支持减少动态效果与系统 `prefers-reduced-motion`。

这些是实现策略，不是内存/CPU 的实测承诺。正式性能验收需原生 release 构建与目标设备数据。

## 后续组装

前端类型与 mock 边界见 [`../docs/archive/FRONTEND-MOCK.md`](../docs/archive/FRONTEND-MOCK.md)。`src/lib/types.ts` 是前端展示模型，`src/lib/gateway.ts` 是可替换的 mock 数据来源；二者不构成后端 IPC 协议。第 20 轮已有事件流接线：`src/lib/tauriGateway.ts` 的 `nativeTransport.subscribeJob` 用 `tauri::ipc::Channel` 收 `JobEventDto`（progress / progress_dropped / finished），传输不支持时显式报错；数据目录由壳在启动时定好，前端只调 `data_directory` 读取。后续先关闭总体验收的接合问题，再接真实实例页面并验证完整安装；接线完成不等于实际窗口事件流已验证。

Rust 线后续数据目录沿用现有项目约束：便携 `data-rust`，系统 `%APPDATA%\YLMCL-rust`，不复用旧版 C# 数据目录。

## 原生运行与真实模式

锁定包管理器、干净构建步骤、模式边界及分项验收见 [NATIVE-RUNBOOK.md](NATIVE-RUNBOOK.md)。默认显式 preview；native 模式不回退 mock。

## native 入口

开始游戏/游戏实例页读取真实持久记录；下载任务页观察真实任务；账号弹窗接真实 Microsoft 设备授权、账号选择/清除/移除，启动只显式传后端账号 ID。人物外观、本地皮肤、Java 环境、备份诊断和设置均通过现有 Gateway 连接真实服务；官方在线皮肤上传、社区资源等未实现能力明确不可用。native 不访问演示 localStorage 作为实例、账号或凭据事实。

`pnpm native:dev` / `pnpm native:build` 自动调用 mode=native 的 Vite 命令，无需环境变量；`pnpm dev` / `pnpm build` 保持浏览器 preview。原生断连不会退回演示实现。

## 2026-11-01 固定候选验证

最新固定候选的分项验收见[M1-FINAL-2026-11-01](../docs/archive/frontend/M1-FINAL-2026-11-01.md)：构建、真实安装/取消/失败重订阅、世界/自然退出、×关闭重开及不重装二次启动链已完成；电脑操作授权已恢复，另补直接原生完整安装与资源采样。早期CPU预算失败与干净Windows缺口保留，最后安静状态样本单列，不用诊断开关或历史产物冒充通过。
