# Git 写入与权限

本文件只管开发写入/权限；接手与记录见 [PROTOCOL](PROTOCOL.md)，命令和Windows排障见 [Git流程](../docs/GIT-WORKFLOW.md)。

## 1. 所有AI写前门禁

代码、测试、fixtures、配置、文档写入前：brief/claim → 核对真实HEAD/diff和归属 → 本人分支/独立worktree → 精确scope。缺项只能只读，不能先写后补。纯只读审查不建分支。

- 每条并行主线一个owner/分支/worktree；分支前缀codex/，新树只放根目录workspaces/，根树为main。同一主线连续复用，不为小提交重建树或重复claim/release。
- 在本人树只写scope，不用主树、stash或切分支代替并行隔离。没有登记也可能有外部写入。
- 交付必须精确暂存、验证、提交本人成果并给SHA；只有diff不算完成。既有未提交成果保留，主控明确接管后补齐Git，不覆盖或代提交未知成果。
- 主控只接明确SHA，在专用集成树合并/复验；开发者默认不合并他人分支或更新共享main；本轮连续包按下述窄例外接收明确依赖。接口不稳定先交最小契约，消费者不猜测。

## 2. 本地权限边界

- leader在用户任务内拥有全仓本地管理权限，可建/接入/调整分支worktree、bootstrap、接管明确成果、提交、合并/cherry-pick、解冲突，不需逐项重复批准；仍限定具体scope、保护其他成果。
- 开发者可管理本人分支/worktree、写scope、精确暂存和提交；只读fetch可同步引用，不自动pull/merge。不能仅凭角色扩大任务。
- 主控更新main仅在干净主树，优先ff-only；有冲突保留双方实际成果。开发者禁止在共享脏树pull/切换main。
- 修改config限本仓库任务所需非敏感配置，不改全局、不写凭据。
- 删除本地分支/worktree前确认成果已保留、无未提交数据/后台写入，并由主控确认；不强制批量清理，target可能有世界/证据。
- reset --hard、clean -fd/-fdx、破坏性恢复、GC/prune、删除共享引用、amend/rebase已发布历史和force push默认禁止；每项需用户单独授权与可恢复方案，不能用于清除未知现场。
- 推送任何分支/标签需用户命令，本地集成/测试通过不构成推送授权。历史一次强推授权不持续生效。

### DOWNLOAD-PACK 的明确委托（H-048）

仅限docs/DOWNLOAD-PACK.md的M0–M4：执行者可在本人独立树接入另一执行者已提交、范围明确的依赖SHA用于本包消费，导入不改变原文件owner，不把对方CURRENT/session当写权限。ds-reviewer可在指定质量候选树合并双方已交SHA、解归属清楚的机械冲突并验证/提交候选；业务冲突由原owner修补，禁止代提交dirty或手写生产功能。

这些候选/依赖接收无需leader逐项确认。Greenfield当前格式可由owner直接演进并同步消费者，不要求兼容未发布旧格式。不得更新main、推送、创建Release或改历史；质量注明实际输入/未验，已知缺陷不称通过，但不封锁无关实现。范围扩大只为候选组装，不转交生产owner。

<a id="local-versions-delegation"></a>

### 本机版本库与版本设置包的明确委托（H-052）

此委托限 [LOCAL-VERSIONS-PACK](../docs/LOCAL-VERSIONS-PACK.md#dispatch)。`ds-executor`、`gpt-executor` 可在各自独立树接入本包已提交且明确公布的契约或产品依赖 SHA。`ds-reviewer` 可在 `codex/review-local-versions` 组装本包三位产品 owner 已交的明确 SHA，解决归属清楚的机械冲突，提交候选及验证记录。产品修补回原 owner，交付记录写明输入 SHA、范围和未验项。

普通依赖和质量候选接收由执行组协调。接入权只用于本包依赖和质量候选，生产文件和本地会话仍由各自 owner 管理。最终集成和更新 main 归 leader，远端和 Release 仍按本文件的明确授权办理。

### DOWNLOAD-ENGINE 的明确委托（2026-11-10）

用户授权 leader 重新开工并向三身份派卡。本包以 `1d52bc0` 为开工基线，文件 owner 见 `docs/DOWNLOAD-ENGINE-INTERFACES.md`。两个执行者可在独立树接入本包已交、范围明确的依赖 SHA；ds-reviewer 可在本包独立质量树组装三位 owner 的明确 SHA、处理机械冲突并提交候选及证据。业务冲突和生产修补回原 owner，不代提交 dirty。无需逐节点请主控批准；最终整包验收和 main 接收仍归 leader，不授权推送或 Release。

## 3. 接入工作树

已提交基线：`git worktree add -b codex/<topic> workspaces/<tree> <SHA>`，核对HEAD/status后即可接手；只有确需传递未提交输入才plan/bootstrap。源活动session不继承，失败保留现场，不自动删除。

bootstrap不传忽略目录、依赖缓存、WebView、账号凭据或真实实例。依赖按目标锁文件安装/正常复用工具缓存，不复制真实数据提速。移动工作树后以git worktree list和main入口核对路径，别重建已有切片。

## 4. 提交与交接

依次检查status/diff/stat，运行对应模块及受影响下游检查；Rust根、frontend、独立Tauri、真实窗口分别报结果。依赖使用--locked；不改golden或削弱断言。

只 `git add -- <明确本人路径>`；共享脏树禁止add . / add -A。发现他人已暂存内容保留，不擅自unstage。误暂存本人路径可restore --staged；该权限不包含恢复工作文件。

本人新增/手写改动提交前读staged diff、跑`git diff --cached --check`与`node scripts/git-doctor.mjs --check --staged`，核对秘密。纯接入已交SHA核对来源、范围与冲突，再跑受影响检查，不重复通读已审整包或为同一输入反复全仓验收。

提交采用feat/fix/refactor/test/docs/chore(scope)。交付给出基线/SHA、实际文件、接口迁移、检查统计/退出码、未验、剩余dirty归属。交付后停止写入；修补另加提交，不改写已交历史。

## 5. 秘密与个人信息

不得提交：key/client secret、任意token/device_code/Cookie、代理凭据/私钥、DPAPI密文、认证缓存/账号数据库、真实世界/日志/截图、补丁中的秘密，以及真实姓名/邮箱/账号ID/UUID/IP/本机用户名/个人绝对路径。公开fixture用虚构值。忽略规则不能保护已跟踪内容。

Microsoft设备码为公共客户端，client_id不是秘密，不需混淆；access/refresh token才敏感。CurrentUser DPAPI只承诺同用户上下文，不能宣传“程序能用但同用户永远不能解密”。

CurseForge key不进React普通设置/localStorage/DTO/日志/Git；需要持久时复用受保护凭据，失败不回退明文。服务方自有key要对最终用户保密只能放受控服务端，不能硬编码加密后连密钥一起分发。

疑似泄露立即停暂存/提交/推送，不复述值。已提交按泄露处理并由所有者撤销轮换；后续删文件不恢复安全。历史重写/远端清理另获具体授权，不能掩盖或删除他人成果。

## 6. 产品Release单独授权

开发者禁止创建Release；leader也只在用户明确要求创建Release后执行。普通继续、合并、推送、打标签不自动包含发布。版本/目标SHA/制品/渠道需明确，缺关键项先问。

执行前核对干净候选、检查与秘密、制品来源及既有标签；失败保留已发生远端状态，不隐式删Release/重打标签/强推。创建本地标签不自动推送，上传不自动设latest。coord.mjs release仅释放会话。

## 7. 工作区卫生与定期退休

- 切片验收后即清该树构建缓存并退休工作树/已合并分支，不等待固定天数。每周和新包开工前运行 `node scripts/workspace-hygiene.mjs` 补查；默认只读，确认无活动写入者后才可显式 `--apply`，只清干净 linked tree 中超过 24 小时的明确可重建产物，不碰主树、脏树、实例、世界或证据。操作见 [Git流程](../docs/GIT-WORKFLOW.md#工作区定期清理)。
- 工作树和分支不自动删。leader 核对成果已有提交/引用保留、无未提交及未跟踪数据、无有效忽略证据后，逐个执行非强制 `git worktree remove`；仅已合入 main 且不再需要的分支用 `git branch -d`。
- 不按目录时间、旧 CURRENT 或远端 ahead/behind 单独判定废弃；不得为释放空间批量强制移除、清理 Git 对象或删除 `target/test-tmp`。缓存工具不能代替交付与验收记录。

历史完整权限表与逐例说明见 [原文归档](../docs/archive/governance/2026-11-05-main-GIT.md)。
