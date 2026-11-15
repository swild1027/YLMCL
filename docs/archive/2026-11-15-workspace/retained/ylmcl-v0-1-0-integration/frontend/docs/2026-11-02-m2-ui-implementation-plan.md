# M2 Accounts and Launcher UI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 接通原生微软账号与启动身份，并在保留真实功能和明确 preview 能力的前提下重构全部启动器界面。

**Architecture:** Rust contract/AppService 保持唯一业务权威；新增窄 TS account gateway、Tauri 薄命令和只读 UI observer。React 使用新的 shell/home 组件与共享样式，native 实例仍由一个控制器读取服务记录，preview 继续使用独立 mock gateway。

**Tech Stack:** React 19、TypeScript、Vite、Lucide、Node test/tsx、Tauri 2、Rust、现有 `@tauri-apps/plugin-opener`。

**Spec:** `frontend/docs/2026-11-02-m2-ui-design.md`

## Global Constraints

- 只写 `frontend/`，不修改 Rust 业务 crate、根 Cargo 文件或 contract DTO。
- 不传/存 token、device_code 或 Client ID；认证、刷新、DPAPI 和账号索引只在 AppService。
- preview/native 构建时分离；任何 IPC 失败不得回退 preview。
- 使用现有依赖，不新增 UI/font/icon/runtime 依赖；不提交或推送 Git，除非用户另行明确授权。
- 每项改动先写可失败测试，再实现；不为通过测试削弱断言或改写既有 golden。

## Review Focus

- 关闭弹窗/重复开始授权：必须停止观察并取消活跃 attempt，迟到快照不得复活界面（Task 2）。
- 非官方或带凭据的 verification URI：壳必须拒绝，IPC 不开放任意 URL（Task 1）。
- 选中账号需重登/被移除：启动不得静默变成另一账号或离线成功（Task 3）。
- 长实例名、UUID、路径和后端错误：不得破坏布局或丢失可诊断信息（Task 4，浏览器检查）。
- 减少动态效果、窄窗口和既有主题：主操作、焦点与功能不得消失（Task 4，浏览器检查）。

---

### Task 1: 原生账号传输与 Tauri 薄命令

**Files:**
- Create: `frontend/src/lib/nativeAccountsGateway.ts`
- Create: `frontend/src-tauri/src/accounts.rs`
- Modify: `frontend/src-tauri/src/lib.rs`
- Modify: `frontend/src/lib/nativeInstancesGateway.ts`
- Test: `frontend/tests/nativeAccountsGateway.test.ts`
- Test: `frontend/tests/nativeInstancesGateway.test.ts`

**Interfaces:**
- Consumes: contract v2 `StartAuthRequest`、`AuthAttemptSnapshot`、`AccountsResponse`、`AccountTargetRequest`、`AuthAttemptTargetRequest`。
- Produces: `nativeAccounts.list/start/status/cancel/select/remove/openVerification`；`nativeInstances.launch(instanceId: string, accountId?: string)`。

- [ ] **Step 1: 写失败的原生传输测试**
  - 断言命令名与 camelCase 外层参数、snake_case DTO 完全对应。
  - 断言账号摘要只含 `account_id/player_name/player_uuid/needs_reauth`，后端错误对象原样 reject。
  - 断言 `openVerification("auth-1")` 只传 `attemptId`。
  - 在实例测试断言 `launch("i-1", "msa-1")` 传 `{ instanceId, accountId }`，未选账号时不产生伪造 ID。

- [ ] **Step 2: 运行测试并确认因模块/方法缺失而失败**
  - Run: `pnpm test -- tests/nativeAccountsGateway.test.ts`（若现有 script 不接受文件参数，则用 `tsx --test` 直接执行同一文件）。
  - Expected: FAIL，不能先改测试适应实现。

- [ ] **Step 3: 实现 TS wire mirror 和 Rust 命令**
  - `start_auth` 直接 await `AppService::start_auth`；同步 list/select/remove/status/cancel 用 `spawn_blocking`。
  - `open_auth_verification(attempt_id)` 从服务快照读取 URI，仅允许本次官方 Microsoft HTTPS 地址；拒绝其他 host、scheme、userinfo，随后调用现有 opener plugin。
  - 在 `generate_handler!` 注册固定命令；launch command 增加可选 `account_id` 并填入既有 `LaunchRequest`。

- [ ] **Step 4: 写壳 URI 白名单测试并运行前后端相关测试**
  - 接受后端实际返回的官方 URI；拒绝 `http:`、任意域、`https://user:pass@...` 和非字符串边界输入。
  - Run: `pnpm test` 与 `cargo test --manifest-path src-tauri/Cargo.toml --offline --locked`。
  - Expected: 全部 PASS；无 token/device_code 出现在测试调用或快照字段。

- [ ] **Step 5: 检查点**
  - Run: `git diff --check -- frontend`；记录改动和测试统计，不提交。

### Task 2: 账号展示 store、授权观察器与弹窗

**Files:**
- Create: `frontend/src/lib/nativeAccountStore.ts`
- Create: `frontend/src/lib/authAttemptObserver.ts`
- Create: `frontend/src/components/NativeAccountDialog.tsx`
- Modify: `frontend/src/App.tsx`
- Test: `frontend/tests/nativeAccountStore.test.ts`
- Test: `frontend/tests/authAttemptObserver.test.ts`

**Interfaces:**
- Consumes: Task 1 `nativeAccounts`。
- Produces: `useNativeAccounts()` 返回安全账号快照及 list/select/remove actions；`observeAuthAttempt(initial, signal, onSnapshot)` 仅观察后端 attempt；`NativeAccountDialog`。

- [ ] **Step 1: 写 store/observer 失败测试**
  - store 加载空列表、选择、移除和错误，不将账号写入 localStorage。
  - observer 在 `succeeded/rejected/failed/expired/cancelled` 停止；`waiting_for_user → verifying → succeeded` 按快照间隔查询。
  - Abort 后不再调用 status；关闭时活跃 attempt 由弹窗 effect 调 cancel，迟到结果不发布。

- [ ] **Step 2: 运行两个测试并确认 FAIL**

- [ ] **Step 3: 实现最小 store 和可 Abort 的 observer**
  - 使用 `useSyncExternalStore`，只在 native 界面加载；observer 是 UI 查询，不实现 OAuth 轮询或重试认证。
  - 使用 revision/AbortSignal 防止旧请求覆盖新状态；不在空闲账号列表上启动定时器。

- [ ] **Step 4: 实现真实账号弹窗并接入 App**
  - 展示账号、选择/移除确认、需重登、user_code 复制、官方页打开、取消和重试。
  - 成功后刷新列表，用户点击“使用此账号”再 select。
  - App 在 native 显示真实账号入口，在 preview 保留现有演示账号/皮肤入口；移除侧栏装饰和重复标语。

- [ ] **Step 5: 运行测试并确认 PASS**
  - Run: `pnpm test`。
  - Expected: 新测试和既有测试全部 PASS，无未释放 observer。

- [ ] **Step 6: 检查点**
  - Run: `git diff --check -- frontend`；记录实际行为，不提交。

### Task 3: 原生实例主路径与启动身份

**Files:**
- Modify: `frontend/src/pages/NativeInstances.tsx`
- Create: `frontend/src/components/NativeInstanceEditor.tsx`
- Create: `frontend/src/components/NativeInstanceCreate.tsx`
- Modify: `frontend/src/components/NativeRuntime.tsx`
- Test: `frontend/tests/nativeInstancesGateway.test.ts`

**Interfaces:**
- Consumes: Task 1 launch account ID；Task 2 `useNativeAccounts`。
- Produces: `NativeInstances({ view: "home" | "library", onOpenJob })`；编辑器/创建区仍调用既有 `nativeInstances` controller actions。

- [ ] **Step 1: 固定启动身份与现有实例行为回归**
  - 保持 Task 1 account_id 测试和既有 create/rename/select/install 测试不变并确认当前失败点仅是新接合缺失。

- [ ] **Step 2: 抽出编辑器与创建区，保持 controller 单一数据源**
  - 不重写实例 DTO、不把服务记录放 localStorage；编辑中刷新不得覆盖用户草稿。
  - 问题记录、离线 UUID、安装修订、会话和日志继续可查看。

- [ ] **Step 3: 实现首页/实例库两种视图**
  - home：当前实例主舞台、身份/Java/内存/安装/会话仪表和主操作。
  - library：搜索、选择、安装/校验、创建、配置；不堆叠全部表单。
  - `NativeRuntime` 显示选中正版或实例离线身份，传显式 account_id；需重登提供账号入口，失败原样展示。

- [ ] **Step 4: 运行测试和 TypeScript build**
  - Run: `pnpm test`、`pnpm run build`。
  - Expected: PASS；无新 `any`、无未使用接口。

- [ ] **Step 5: 检查点**
  - Run: `git diff --check -- frontend`；记录 controller/component 边界，不提交。

### Task 4: 融合视觉与全部可见/交互界面

**Files:**
- Create: `frontend/src/shell.css`
- Modify: `frontend/src/styles.css`
- Modify: `frontend/src/App.tsx`
- Modify: `frontend/src/pages/{Home,Instances,Resources,Downloads,Runtime,Tools,Settings}.tsx`
- Modify: `frontend/src/pages/{secondary,tools}.css`
- Modify: `frontend/src/components/{AccountDialog,CreateDialog,InstanceDialog,LaunchDialog,PlayerPreviewDialog,SkinChangePanel,NativeConnection,NativeUnavailable,NativeRuntime,Dialog,ErrorBoundary}.tsx`
- Modify: `frontend/src/components/{player-model,skin-preview}.css`
- Review/integration only: `frontend/src/components/{PlayerModel,SkinAvatar,Terrain,VirtualList,VirtualGrid}.tsx`（保留渲染/虚拟化职责，统一承载界面与交互状态，不重写算法）

**Interfaces:**
- Consumes: Task 2/3 的新组件和现有 routes、preview gateway、设置主题。
- Produces: 统一 shell token、首页仪表、全部路由/弹窗/共享状态的工具栏、表单、列表、详情和反馈视觉；不改任何 route 或 gateway signature。

**Interfaces:**
- Consumes: Task 2/3 的新组件和现有 routes、preview gateway、设置主题。
- Produces: 统一 shell token、首页仪表、内容页工具栏/列表/详情视觉；不改任何 route 或 gateway signature。

- [ ] **Step 1: 固定 preview 功能回归**
  - 既有 `gateway.test.ts`、`subscription.test.ts`、`skins.test.ts`、`window.test.ts` 不删除；运行并记录基线。

- [ ] **Step 2: 实现 shell 与设计 token**
  - 使用规范中的颜色、字体、非对称首页、分组导航和物品栏式启动区；保留明暗与六群系。
  - 不新增持续动画、远程素材、emoji、紫色渐变或禁用的通用字体。

- [ ] **Step 3: 重构 preview 首页与原生实例视图**
  - 删除装饰坐标、资源推广重复区、重复快捷入口、诗性页脚和无信息状态。
  - 保留实例选择/管理/启动、当前玩家、任务/环境真实摘要和最近实例。

- [ ] **Step 4: 统一其他页面并删除无意义元素**
  - 保留全部筛选、视图切换、弹窗、任务操作、Java、备份诊断和设置字段。
  - 精简副标题、重复计数与假健康状态；未实现 native 页面继续明确不可用。

- [ ] **Step 5: 浏览器逐路由与交互后状态验证**
  - 检查 home/instances/resources/downloads/java/tools/settings、创建/账号/人物/启动/命令弹窗。
  - 逐一打开操作后的详情、确认、展开、日志、订阅/停听/重订阅、授权等待/终态和错误/空/加载界面；冗余旧面板合并到统一工作区。
  - 核对离线=岩灰、LittleSkin=青绿、微软=炉火金、需重登/失败=红石橙，文字/图标状态不依赖颜色 alone。
  - 检查 1280×720、较窄桌面、浅色/深色、至少森林与末地、减少动态效果；长文本不溢出。
  - 运行颜色/字体/icon/layout 自审；现有末地紫色是规范明确的唯一主题例外。

- [ ] **Step 6: 运行前端完整验证**
  - Run: `pnpm test`、`pnpm run build`、`git diff --check -- frontend`。
  - Expected: PASS，无丢失既有路由或操作；不提交。

### Task 5: 原生验证、文档与协作交接

**Files:**
- Modify: `frontend/README.md`
- Modify: `agents/gpt-executor/CURRENT.json`（仅通过 coord 工具）
- Modify: `agents/gpt-executor/NOTES.md`、`agents/LOG.md`（仅通过 coord record）

**Interfaces:**
- Consumes: Task 1–4 的实现和测试。
- Produces: 可复现运行/验证说明、真实证据与未关闭门。

- [ ] **Step 1: 独立 Tauri 验证**
  - Run: `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --offline --locked -- -D warnings`、`cargo test --manifest-path src-tauri/Cargo.toml --offline --locked`、`pnpm native:build`。
  - Expected: 分别记录 exit code 和测试统计；不得以根 workspace 结果代替。

- [ ] **Step 2: 原生窗口真实接合检查**
  - 用独立数据目录启动同版 release；读取空账号列表、创建/选择实例、打开授权并取消，核对没有 preview localStorage 业务事实。
  - 若用户完成真实授权，再验证账号选择/重开/正版启动；否则只标“真实服务授权待用户完成”，不称 M2 闭环通过。

- [ ] **Step 3: 检查工作区和文档**
  - 更新 README 的真实账号能力、preview 边界、运行与验证入口。
  - `git status --short` 检查新文件；只删除本轮明确生成的无用临时产物，保留既有 target/test 数据。

- [ ] **Step 4: 记录并释放身份**
  - checkpoint 写实际文件、命令统计、遗留与下一步；record 追加共享和本人记录；release 前停止本轮 dev server/原生观察任务。
  - 结论区分 implemented / verified / unverified，不自称独立审查或最终验收。
