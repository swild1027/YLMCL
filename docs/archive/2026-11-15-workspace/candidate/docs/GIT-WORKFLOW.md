# Git 开发与 Windows 工具环境

Git 是本仓库的版本管理工具；Kimi 的 Bash 是本机运行依赖。`git.exe` 可用不代表已安装 Bash，修改分支/提交不能修复缺少 Bash。此文是维护指南，阶段计划仍只有 ROADMAP。Agent 的开发/主控权限、并行 worktree、敏感信息和产品 release 门禁另见 [agents/GIT.md](../agents/GIT.md)。

## Kimi 提示 Git Bash was not found

Kimi 官方要求 Windows 安装 Git for Windows；自定义安装位置可用 `KIMI_SHELL_PATH` 指向 `bash.exe`。Codex 内附的精简 Git 可以提交代码，但本机这份没有 Bash。不要把变量指向 git.exe、PowerShell 或 WSL 启动器。

1. 从 [Git for Windows 官方站](https://gitforwindows.org/) 安装完整 Git for Windows；可用当前用户安装或官方 PortableGit，无需卸载 Codex 的 Git。安装器下载/执行若被工具策略拒绝，由用户手动完成安装。
2. 新开 PowerShell，核对安装位置，再设置用户环境变量。以下按标准安装路径示例，便携版改成实际路径：

```powershell
$kimiBashPath = 'C:\Program Files\Git\bin\bash.exe'
if (-not (Test-Path -LiteralPath $kimiBashPath)) { throw '请先填入已安装的 bash.exe 真实路径' }
& $kimiBashPath --noprofile --norc -c 'printf "bash-ready\n"; git --version'
if ($LASTEXITCODE -ne 0) { throw 'Bash 验证失败，未设置变量' }
[Environment]::SetEnvironmentVariable('KIMI_SHELL_PATH', $kimiBashPath, 'User')
$env:KIMI_SHELL_PATH = $kimiBashPath
```

3. 完全退出并重开承载 Kimi 的编辑器/桌面程序，再启动会话。已有进程不会自动继承新变量；若宿主由其他工具启动，该父进程也需重新启动。此处验证 Bash 可用，Kimi 实际发消息成功另行确认。

也可用仓库提供的 PowerShell 7 配置脚本；它仅在验证 Bash 后设置用户变量，不下载程序、不改 PATH：

```powershell
pwsh -File scripts/setup-git-windows.ps1 -ConfigureKimi -BashPath 'C:\Program Files\Git\bin\bash.exe'
```

```powershell
node scripts/git-doctor.mjs --require-bash
```

依据：[Kimi 安装说明](https://github.com/MoonshotAI/kimi-code)、[KIMI_SHELL_PATH 官方说明](https://www.kimi.com/code/docs/en/kimi-code-cli/configuration/env-vars)。不将机器绝对路径写入仓库配置，也不提交账号令牌。

## 开始与结束一个开发切片

先 `git status --short`、`git log -5 --oneline`，再读 agents 接手入口并认领。脏工作区先确认归属；不为了拉取或切分支而 reset、自动 stash 或覆盖别人的文件。

本仓库约定短期分支 `codex/<topic>`，一个分支对应一个可验收切片。共享文件夹一次只有一个当前分支；在里面创建四个分支不能隔离四个人的文件。已有并行写入时保持当前分支，由协调规约划分文件；需要独立分支时在 `ylmcl-rust/workspaces/` 内创建 linked worktree，不要再扩散到 default-workspace 的同级目录。

### AI 直接接入 linked worktree

普通 `git worktree add` 只取得目标 HEAD，不传未提交内容。输入已完整提交时直接建树、核对HEAD/status并接手即可；同一主线后续复用工作树。**只有确需带入必要未提交输入时**，在权威主树按下面步骤plan/bootstrap；不能凭源活动session获得写权限：

```powershell
git worktree add --detach workspaces/ylmcl-<topic> HEAD
node scripts/worktree-bootstrap.mjs --target workspaces/ylmcl-<topic> --plan
node scripts/worktree-bootstrap.mjs --target workspaces/ylmcl-<topic>
```

需要短期分支时，把第一条改为 `git worktree add -b codex/<topic> workspaces/ylmcl-<topic> HEAD`。目标目录/分支存在时先检查，不强制覆盖。然后让 AI 直接进入目标目录，按通常入口接手：

```powershell
cd workspaces/ylmcl-<topic>
node agents/coord.mjs brief <身份>
```

bootstrap 只接受同一 Git common dir、相同 HEAD 且没有已跟踪或未跟踪修改的目标。它应用主工作树的 tracked diff，复制允许范围内的未提交源码、文档和 fixtures；忽略目录、未知根文件、明显秘密/凭据文件、实例、`target/`、`node_modules/` 和 WebView 不复制。`--plan` 只检查不写目标；正式同步记录 `target/ai-worktree/bootstrap.json` 和快照 SHA-256，并检查源文件在复制期间没有变化。失败时不自动删除或回滚目标现场。

复制来的活动 session 在目标中清除，revision 保留，目标 AI 重新 brief/claim；源工作树 session 不变。两个工作树的 CURRENT/LOG 仍是各自快照，**不是跨目录锁或自动同步**。源文件 owner、集成方和后续改动归属必须明确；不能两边把同一文件当独立成果重复集成。目标里的快照修改也不能 reset/stash 当垃圾清理。

已有完整提交基线时可直接使用 worktree，不必复制旧未提交成果。结束前确认所有改动已保留，才移除明确不用的工作树；不运行带强制参数的批量清理。

### 工作区定期清理

每个切片验收后即清理该树缓存并退休工作树/已合并分支，不等待固定天数。每周以及新开发包开工前，leader 再从主树运行 `node scripts/workspace-hygiene.mjs` 补查残留。默认只读列出各工作树的 dirty/merged 状态、可重建缓存和未检出的已合并分支；补充清理只处理超过 24 小时的缓存。确认没有活动写入者后，才运行：

```powershell
node scripts/workspace-hygiene.mjs --apply --older-than-days 1
```

`--apply` 只删除干净的 linked worktree 中超过保留期的 `target/debug`、`target/release`、前端依赖/构建目录、独立 Tauri 构建目录，以及 `target/` 下同时带 `CACHEDIR.TAG` 和 `.rustc_info.json` 的一级自定义 Cargo 目录；主树、脏树、缺失树及近期产物跳过。工具不自动删除工作树或分支，也不把 `target/test-tmp`、实例、世界、截图和验收证据当缓存。

切片结束时 owner 先停止写入并交付 SHA。leader 核对提交已进入 `main` 或已由其他引用保留、没有未提交/未跟踪成果、没有仍需保留的忽略文件后，才对明确路径执行 `git worktree remove <path>`；不使用强制批量清理。工作树移除后，仅对 `git branch --merged main` 中确认不再需要的分支执行 `git branch -d <branch>`。未合并、patch 等价关系不明或含唯一引用的分支保留，不用 `git gc/prune` 换取空间。

提交前只暂存自己负责的具体路径，避免共享工作区 `git add -A`。例如只提交本次 Git 工具：

```powershell
git add -- scripts/git-doctor.mjs scripts/git-doctor.test.mjs
git diff --cached --stat
git diff --cached --check
node scripts/git-doctor.mjs --check --staged
git diff --cached
git commit -m "chore(git): add read-only repository diagnostics"
```

示例路径按真实切片替换；其他人的已暂存文件也需要检查。误暂存使用 `git restore --staged -- '具体路径'`，它保留工作文件。源码、fixtures、两份 Cargo.lock 和 pnpm-lock 按对应变更一起提交；实例、游戏/Java 包、密文凭据、WebView、缓存和本机 .env 不提交。Client ID 是公开标识，不能用“隐藏 ID”替代凭据隔离。

提交信息建议 `feat(scope): ...` / `fix(scope): ...` / `refactor(scope): ...` / `test(scope): ...` / `docs: ...` / `chore: ...`，正文说明必要原因。PR 用仓库模板记录行为、契约/迁移、验证和限制；编译、真实窗口、进入世界、正版在线验证分别报告。

## 按模块开发与验证

验证命令在 `scripts/check.mjs` 只有一份定义，CI 调用同一入口。它从仓库根运行，不要求手动切换工作目录；任一步失败立即停止，不修源码、不安装依赖、不改 golden。

```powershell
node scripts/check.mjs --scope all --plan
node scripts/check.mjs --scope repository
node scripts/check.mjs --scope rust
node scripts/check.mjs --scope frontend
node scripts/check.mjs --scope native
```

`--plan` 仅显示命令，不运行构建；执行前按 DEVELOPMENT 安装锁定依赖。`all` 是集成完整检查，不是每次编辑都运行的要求。native 范围包括原生模式前端构建、独立 Tauri workspace 格式和 lib 测试；它仍不等于 release 安装包/窗口/真实游戏验收。

- core/storage/download/orchestrator 的内部切片：开发时先运行对应 crate 的 `cargo test -p <crate> --locked`；集成时跑 rust 范围验证下游。遵守 ARCHITECTURE 中的职责方向，不为独立分支复制接口或公共机制。
- app/CLI/contract 或持久 schema 变化：rust 范围之外，核对 CLI、Tauri、TS 消费者与旧数据样例；跨接口切片再跑 frontend/native，不用根 cargo test 替代独立壳。
- 纯 React 组件或展示模型：frontend；涉及 native Gateway、Tauri 命令、窗口/路径权限时增加 native。UI 状态不成为第二份业务权威。
- Git 工具、协作协议、文档/CI：repository 加文档链接检查；编辑 CI 命令时先用 `--plan` 核对覆盖没有丢失。依赖安装失败与业务测试失败分开记录。

一个 PR 尽量完成一个可独立验收的行为切片。接口跨层时先提交共享 DTO/样例并明确兼容关系，再并行实现消费者；需要相互依赖的提交按次序进入集成分支，不先合入不可编译的消费者。Git 分支只隔离文件修改，不能替代模块封装或状态所有权。

## 提交前快速检查

仓库提供可选的 `scripts/git-hooks/pre-commit`，当前工作副本已通过 Windows 配置脚本启用。它只运行索引与差异检查，不格式化、不自动暂存、不跑耗时构建；CI 始终独立执行检查，不依赖开发者装钩子。

```powershell
pwsh -File scripts/setup-git-windows.ps1 -ConfigureHooks
git hook run pre-commit
```

脚本遇到已有其他 hooksPath 会停止，不覆盖未知钩子。新 clone/worktree 先核对有效的 `git config --get core.hooksPath`；本地配置不会随推送安装到别人电脑。停用仅在确认当前值为 `scripts/git-hooks` 后运行 `git config --local --unset core.hooksPath`。不要用绕过钩子代替修复检查失败。

首次纳入版本控制时，钩子按可执行文件提交：`git add --chmod=+x -- scripts/git-hooks/pre-commit`（同时检查并提交它依赖的脚本）；Windows 文件模式不敏感，不代表 Unix clone 自动获得可执行位。钩子依赖开发所需的 Node；从 GUI 提交前也要确保 GUI 的 PATH 能找到 Node。

## 同步与集成

以下是建议的仓库本地设置（本轮已设置当前工作副本；新 clone 各自执行），不修改全局 Git 配置：

```powershell
git config --local pull.ff only
git config --local push.default simple
git config --local fetch.prune true
```

新工作副本也可执行 `pwsh -File scripts/setup-git-windows.ps1 -ConfigureRepository`，仅配置该仓库；不添加开机任务、自动提交或自动推送。

在自己的干净工作树中 `git fetch origin`，检查 `git log --oneline --left-right HEAD...origin/main`；main 只在已确认无在途写入且可快进时 `git pull --ff-only`。分叉不是损坏，先判定双方成果再选择合并；共享/已发布分支不擅自 rebase、amend 或强推。

交付先有 owner 提交、独立复核和总体接收，再集成到 main。可快进时用 `git merge --ff-only codex/<topic>`；不可快进时由集成方明确处理合并与冲突，不以 reset --hard 丢弃一侧。合并后运行对应验证；推送 main 需要项目既有授权，不能因本地测试通过就自动公开上传。

首次推送个人切片用 `git push -u origin codex/<topic>` 再提 PR。仓库所有者可在 GitHub 为 main 设置 PR 合并、必需 Check、禁止强推/删除；分支保护是远端设置，本地文档不能宣称已开启。只有规则对应的 CI 真正可运行后才设为必需，不能用保护规则掩盖失败。

## 诊断与恢复

```powershell
node scripts/git-doctor.mjs --check
node scripts/git-doctor.mjs --check --integrity
node --test scripts/git-doctor.test.mjs
```

脚本只读取索引、分支/本地 upstream 引用、空白/冲突、已知私有/产物路径及大小写碰撞；不联网、不暂存、不改配置。ahead/behind 仅相对最后 fetch 的本地引用。Bash 缺失默认是工具警告，`--require-bash` 才要求可执行。它不扫描完整历史秘密，也不能代替代码测试、素材来源审核或远端 CI。

`git fsck` 的 dangling 对象不等于损坏，可能保存可恢复成果，不直接 gc/prune。看到 index.lock 先确认 Git 进程及文件归属，不自动删锁。误提交已推送时优先新的 revert 提交；未提交误改从 diff 和 owner 核对后恢复具体路径。禁止无目标地 `git clean -fdx`：忽略目录可能包含真实实例、世界和证据。
