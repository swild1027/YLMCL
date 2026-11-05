# Agent Git 权限与并行工作树规范

本规范约束所有采用 `agents/PROTOCOL.md` 的 agent，目标是让功能切片可以长期、并行、可恢复地开发。命令细节和 Windows 排障见 [docs/GIT-WORKFLOW.md](../docs/GIT-WORKFLOW.md)；任务归属、CURRENT 和记录规则仍以 PROTOCOL 为准。

## 0. 所有 AI 开发的强制门禁

Git 是本项目唯一的底层版本管理方式。所有 AI 对代码、测试、fixtures、配置或文档的实际写入都必须使用本流程；纯只读分析/审查不要求创建分支。

1. **写入前**：完成 brief/claim，核对 HEAD、diff、分支、worktree、任务授权和 scope，并取得本人分支与独立 worktree。缺任一项只能只读，不得先写文件再补手续。
2. **开发中**：只在分配 worktree 的登记 scope 写入；不得用共享主目录、stash 或切分支代替并行隔离。每次中断/交接都保留可核对的 diff 和归属。
3. **交付前**：精确暂存本人文件，检查完整 staged diff 和敏感信息，运行对应验证，由 owner 在本人分支提交。交付必须带提交 SHA；只有未提交 diff 的切片不视为完成开发，主控不得按完成品集成。
4. **集成时**：主控只接收明确 SHA，在专用集成 worktree 合并并复验。开发 agent 不直接更新共享 main，不推送或合并他人分支。
5. **全程**：密钥、凭据和真实个人信息不得提交；推送按用户命令，产品 release 按 §7 的独立命令门禁。

本门禁自 H-037 起适用于新开发切片。既有未提交成果不因此被清理或覆盖；接续者先登记归属，主控在接续/集成时补齐分支和 owner 提交。工具无法阻止一个绕过协议的进程直接写文件，但这类成果不符合交付条件，主控不得验收。

## 1. 角色与基本原则

- **主控 agent**：用户当前指定的集成/最终验收身份；现行为 `leader`，是仅次于用户的项目代理。主控在用户授权的任务范围内可修改仓库任何模块，不受固定前后端边界限制；协调工具仍要求具体、可检查的 task scope，以防并发覆盖。主控可直接对接用户，自主创建/接入/调整分支和 worktree、执行 bootstrap、划分 scope、提交本人或已明确接管的切片、合并/cherry-pick、解决冲突，以及在确认成果保留后清理具体 worktree/分支。这些日常本地操作不需要用户逐项批准；远程推送、产品 release、密钥和不可逆清理仍按本规范的用户命令与安全门禁执行。
- **开发 agent**：当前获得实现切片的身份，通常为 `ds-executor` 或 `gpt-executor`。只对自己的分支、工作树和登记 scope 有写权限。
- **审查身份**：默认只读。只有用户同时明确授予实现/集成任务时，才取得对应写权限；审查结论不授权修改他人代码。
- 最新用户命令优先。角色由当前任务决定，不因固定代号永久获得 Git 权限。
- 文档和协调工具是协作约束，不是操作系统权限或 Git 身份认证。发现绕过规范的写入时保留现场、核对归属，不用 Git 命令覆盖或报复性清理。

所有身份共同遵守：

1. 开始前核对 `git status --short`、HEAD、当前分支、worktree 和 CURRENT；未登记不等于无人写入。
2. 一个切片一个 owner、一个分支、一个独立 worktree；同一文件同一时刻只有一个生产写入者。
3. 不暂存、提交、删除、恢复或移动他人改动；不把共享主工作树当成并行隔离环境。
4. 不自动提交、推送、打标签、发布或清理。以下权限只覆盖任务需要的本地操作。
5. 命令失败先保留输出和现场；不用 `reset --hard`、强制删除或扩大权限来清障。

## 2. Git 操作权限矩阵

“允许”仍以已取得对应任务为前提；空白/禁止项不能由 agent 自行扩大。

| 操作 | 开发 agent | 主控 agent |
|---|---|---|
| `status` / `diff` / `log` / `show` / `branch --list` / `worktree list` | 允许，只读 | 允许，只读 |
| 创建分配给自己的短期分支和 linked worktree | 允许，仅限本人切片 | 允许，另可创建集成分支/worktree |
| 在自己的 worktree 修改登记 scope | 允许 | 仅本人实施或集成 scope |
| 精确 `git add -- <本人路径>`、误暂存后 `git restore --staged -- <本人路径>` | 允许 | 允许；还要识别索引中他人已暂存内容 |
| 在本人短期分支提交自己的完整切片 | 允许，验证后提交并报告 SHA | 允许 |
| 合并、cherry-pick、集成分支冲突处理 | 禁止，除非用户另授集成任务 | 允许，仅在专用集成 worktree 和明确任务中 |
| `git fetch` | 允许只读同步远端引用；不自动 pull/merge | 允许；集成前核对分叉 |
| `git pull` / 切换或更新共享 `main` | 禁止在共享脏工作树执行 | 仅专用干净工作树且优先 `--ff-only` |
| 推送功能分支 | 默认禁止；需用户明确命令 | 需用户明确命令 |
| 推送 `main`、其他共享分支或标签 | 禁止 | 需用户明确命令；本地测试通过不构成授权 |
| 创建产品 release | **禁止** | **仅在用户明确命令后执行，见 §7** |
| amend/rebase 已发布历史、force push、删除共享分支 | 禁止 | 默认禁止；每项都需用户单独明确授权 |
| `reset --hard`、`clean -fd/-fdx`、批量强制清理、GC/prune 对象 | 禁止 | 默认禁止；不得用于处理归属不明或含成果的现场 |
| 删除 worktree/本地分支 | 仅本人已交付、无未提交内容且主控确认可清理后 | 核对归属和成果保留后执行，不强制批量清理 |
| 修改 Git config | 仅任务需要的本地非敏感配置；不改全局配置 | 可配置本仓库既有工具；不改全局配置或写入凭据 |

`git restore --staged` 只移动索引状态，不等于允许恢复工作文件。任何会丢失工作文件内容的 `restore`、`checkout -- <path>`、`reset` 都先确认具体路径、归属和可恢复副本。

### 两个 release 不是一回事

- `node agents/coord.mjs release ...` 是**释放协作会话登记**，各身份在交接结束时按 PROTOCOL 执行，不属于产品发布。
- 产品 release 是版本标签、GitHub Release、发布提交/制品上传或对外发布动作，只适用 §7 的用户命令门禁。

## 3. 并行开发的工作树布局

共享目录只保留当前主工作树，不在同一目录里靠切分支模拟并行。推荐：

```text
ylmcl-rust/                    # 权威主工作树，不在此并行写多个切片
../ylmcl-<topic-a>/            # 开发 A：codex/<identity>-<topic-a>
../ylmcl-<topic-b>/            # 开发 B：codex/<identity>-<topic-b>
../ylmcl-integration-<stage>/  # 主控：专用集成分支
```

分支继续沿用 `codex/<topic>`；并行时加入身份或唯一主题避免重名。一个分支不能同时 checkout 到两个 worktree。分支隔离文件，不替代模块边界、契约兼容或状态所有权。

主控分配切片时必须给出：

- 目标、唯一 owner、可写 scope 和明确不做的范围。
- 基线提交、分支名、worktree 路径及是否需要主工作树未提交快照。
- 共享接口的 owner/消费者和集成顺序；未冻结的接口不让多个切片各自发明。
- 交付证据、剩余限制和集成目标，不以“各自完成”代替最终集成。

## 4. 创建和接入功能 worktree

### 4.1 基线已完整提交

在权威主工作树执行，目标目录必须不存在或经核对可安全使用：

```powershell
git worktree add -b codex/<identity>-<topic> ../ylmcl-<topic> <已确认基线SHA>
cd ../ylmcl-<topic>
node agents/coord.mjs brief <身份>
```

进入后重新 claim；源工作树的活动 session 不是目标工作树的写入权。

### 4.2 切片依赖主工作树未提交成果

普通 `git worktree add` 不会复制未提交代码、最新计划或协作状态。先由主控确认这些成果属于本切片输入，再运行：

```powershell
git worktree add --detach ../ylmcl-<topic> HEAD
node scripts/worktree-bootstrap.mjs --target ../ylmcl-<topic> --plan
node scripts/worktree-bootstrap.mjs --target ../ylmcl-<topic>
git switch -c codex/<identity>-<topic>
node agents/coord.mjs brief <身份>
```

先读 plan，再正式同步。目标必须属于同一仓库、与源 HEAD 相同且完全干净；失败时保留部分现场供核对，不自动删除。bootstrap 不复制忽略目录、凭据、明显秘密文件或未知根文件，也不能把两个工作树的 CURRENT/LOG 变成跨目录锁。

依赖、构建缓存和真实账号数据不随快照自动获得。按目标 worktree 的锁定清单安装/复用正常开发依赖；不复制 `target/`、`node_modules/`、WebView、账号凭据或真实实例来“加快并行”。

## 5. 开发、提交与交付

开发 agent 在自己的 worktree 中：

1. 按 scope 实现，接口变化先按约定冻结 DTO/样例；消费者不与未稳定接口并行猜测。
2. 运行模块检查及受影响下游检查；原生、真实窗口、真实登录、进入游戏分别报告，不用编译代替业务结果。
3. 检查完整状态，不只检查自己记得的文件：

```powershell
git status --short
git diff --check
git diff --stat
```

4. 只精确暂存本人切片，禁止共享工作区中的 `git add -A` / `git add .`：

```powershell
git add -- <明确文件或目录>
git diff --cached --name-only
git diff --cached --check
node scripts/git-doctor.mjs --check --staged
git diff --cached
```

最后一条由开发者在本地审阅内容；不要把含敏感值的差异贴进聊天、日志或 PR。发现他人已暂存内容时只报告并保留，不擅自 unstage。

5. 用 `feat/fix/refactor/test/docs/chore(scope): ...` 提交本人完整切片。提交后交付：SHA、基线、实际文件、接口/迁移影响、命令与完整统计、未验证项、剩余脏文件归属。
6. 交付后停止写入；后续修补新增提交，不改写已交付或已推送历史。

主控集成前重新核对 SHA 和状态，在专用集成 worktree  fetch/合并；不按旧审查结论接收已变化的代码。可快进时优先 `--ff-only`，需要 merge commit 时保留双方成果并明确解决冲突。依赖切片按接口顺序集成，每个组合运行对应检查。

worktree 只有在提交已集成或另有明确保留、无未提交成果、后台进程已停止后才可移除。`target/` 或测试目录可能仍有真实实例和证据；移除前按任务要求保留，不直接强制删除整棵树。

## 6. 密钥、凭据与个人信息

### 6.1 不得进入 Git 的内容

- API key、client secret、access/refresh token、设备码响应、Cookie、代理/VPN 凭据、私钥、密钥库、DPAPI 密文文件及任何可恢复出秘密的本地材料。
- `.env`、`.git-credentials`、认证缓存、账号数据库、真实实例/世界/日志，以及包含这些内容的补丁、压缩包、截图和验收证据。
- 真实姓名、邮箱、电话、账号 ID/XUID、真实玩家名/UUID、IP、本机用户名和绝对个人路径等个人信息；公开 fixture 使用明确虚构值。
- 真实个人信息即使已经加密或脱敏不充分，也不提交。`agents`、NOTES、CURRENT、CI 日志和 PR 与源码遵守同一规则。

`.gitignore` 只是第一道防线：已跟踪文件不会因新增忽略规则自动安全，`git add -f` 也能绕过忽略。提交前必须同时检查索引内容、文件名和实际差异；不能仅依赖路径扫描或密钥正则证明“没有秘密”。

### 6.2 本启动器的准确边界

- Microsoft 设备码流程是 OAuth **公共客户端**。`client_id` 是随请求发送的公开应用标识，不是密码；当前实现没有 client secret。哈希、Base64 或把 ID 加密进客户端都不能提供秘密性，也不需要这样做。
- 登录后真正敏感的是 refresh/access token。当前 refresh token 使用 Windows **CurrentUser DPAPI** 保存，只有同一 Windows 用户上下文能按设计解密；其他用户或其他机器不能直接使用该密文。程序登录时必须能解密，因此不存在“同一用户下谁都解不出来但仍能自动登录”的实现。
- CurseForge API key 是秘密。当前 preview 只把输入保存在页面内存，离开/清除即丢弃，没有真实 CurseForge 下载或持久化 key。后续真实实现默认由用户本地提供，经后端内存使用，不进入 React 普通设置、localStorage、contract、日志、fixtures 或 Git。
- 若以后提供“记住 key”，复用受保护凭据边界（Windows CurrentUser DPAPI），失败时明确报错且不回退明文。不要把 key 和解密密钥一起硬编码进客户端；那只是可逆混淆。若要求最终用户完全看不到服务方自有 key，只能由受控服务端持有并代理请求，不能靠本地加密实现。

### 6.3 疑似泄露时

1. 立即停止暂存/提交/推送，保留现场，不在聊天或记录中复述秘密值。
2. 未提交时用精确 unstage/编辑移除；不要为掩盖泄露而删除他人文件。
3. 已提交或已推送视为泄露：由用户/服务所有者撤销并轮换 key/token。删除文件或后续普通提交不能让旧秘密重新安全。
4. 历史重写、强推、Release 替换和远端清理由主控在用户逐项明确命令后执行；先评估其他 worktree、克隆和已发布制品影响。
5. Microsoft 公共 client ID 本身不按 secret 泄露处理；真正 token 或 CurseForge key 泄露必须轮换。

## 7. 产品 release：用户命令门禁

任何 agent 都不得因里程碑完成、测试通过、分支合并或“准备发布”而自行创建 release。

- 开发 agent 永远不执行 release 创建；它只能准备候选提交、变更摘要和验证证据。
- 主控只有在用户当前命令明确要求“创建 release”时才能执行。普通“继续”“完成开发”“推送”“打标签”不自动扩展成发布授权。
- 用户命令或已确认上下文必须能唯一确定版本、目标提交、制品和发布渠道；缺少任一项先问，不自行决定版本号或公开范围。
- 执行前主控核对精确提交、干净集成树、必需检查、秘密/个人信息、制品来源和标签是否已存在。验证通过仍不产生新的发布权限。
- 只执行用户命令覆盖的步骤；创建本地标签不自动推送标签，上传制品不自动设为 latest，创建 Release 不自动追加其他公开操作。
- 失败时保留已发生的远端状态并报告；不通过删除 Release、重打标签或强推来隐式重试。

## 8. 最小交接清单

每个并行切片结束前，CURRENT 和交付摘要至少能回答：

- 分支/worktree、基线 SHA、交付 SHA、未提交路径及归属。
- 实际改动和接口/迁移影响，是否与其他切片共享文件。
- 运行过的命令、完整统计、未运行/失败项目及真实业务边界。
- 秘密与个人信息检查结果；是否有真实账号、实例、日志或截图进入产物。
- 集成顺序和后续清理条件。

主控最终报告本地提交、集成、推送、标签和 release 的实际状态；未执行的操作明确写“未执行”，不把权限规范写成远端分支保护已经开启。
