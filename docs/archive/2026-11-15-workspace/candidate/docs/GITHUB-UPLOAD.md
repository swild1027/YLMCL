# 把当前仓库上传 GitHub（Windows / PowerShell）

本仓库已有 .git 与 main，不需要 git init。先用 git status 和 git log 核对当前状态：若交付已有本地提交且工作树干净，可直接进入远端关联步骤；否则先提交完整源码再推送。源码上传与发布可执行安装包分开；本轮尚无安装器/签名。验收状态见 archive/ACCEPTANCE-2026-11-01.md。

## 1. 准备空远端

在 GitHub 登录，点击 New repository，输入仓库名（例如 YLMCL），选择公开或私有。创建时不要勾选 README、.gitignore 或许可证初始化，以免产生另一条历史。创建后复制 HTTPS 地址。

## 2. 检查本地

在 PowerShell 执行：

~~~powershell
Set-Location 'C:\Users\<local-user>\Documents\deepseek-harness\default-workspace\ylmcl-rust'
git status --short
git branch --show-current
git remote -v
git diff --check
git status --short --ignored
~~~

确认 target、node_modules、dist、WebView、真实实例/世界/Java包、.env、debug.log 没有作为新增源码。保留根和Tauri两份Cargo.lock、frontend/pnpm-lock.yaml、fixtures、agents接手文件、文档和资源来源。不要用 -f 强制加入忽略文件。

如果本机尚未配置提交身份，仅为本仓库设置（把示例改为本人资料；邮箱可用GitHub提供的noreply地址）：

~~~powershell
git config user.name '你的名字'
git config user.email '你的提交邮箱'
~~~

## 3. 提交完整交付

先确认其他执行者已结束写入，然后：

~~~powershell
git switch -c codex/m1-acceptance
git add -A
git diff --cached --stat
git diff --cached --name-only
git diff --cached --check
~~~

检查暂存清单，特别是此前未跟踪的 app/instances.rs、runtime.rs、instance_service.rs、contract/instances.rs、storage/lease.rs、Tauri/instances.rs/startup.rs、前端真实页面与锁文件。不要只提交壳。

如误暂存某文件，用 git restore --staged -- '具体路径' 撤销暂存（保留工作文件）。若清单正确：

~~~powershell
git commit -m "feat: integrate M1 offline launcher and document acceptance"
git switch main
git merge --ff-only codex/m1-acceptance
git status --short
~~~

若分支名已存在，先检查它而非强制重置。若 main 已前进、ff-only失败，保留现场检查双方差异，不使用 reset --hard 或强推。

## 4. 关联远端并上传

把下面地址改成步骤1的真实地址：

~~~powershell
git remote add origin https://github.com/你的用户名/YLMCL.git
git remote -v
git push -u origin main
~~~

若已有 origin，先确认其地址。地址正确则跳过 add；确需更换时再运行 git remote set-url origin '真实地址'。不要覆盖不认识的远端。认证按Git/GitHub显示的浏览器或凭据流程完成；不要把密码或token写进URL/源码。

若远端不是空库导致push被拒，先 fetch 查看远端历史再决定如何整合；不要直接 --force。

## 5. 上传后核对

刷新GitHub确认新增源码、两份Cargo.lock、前端锁、公开 README、docs/DEVELOPMENT.md、架构/契约索引齐全。打开 Actions 查看 Check 工作流，失败时查看对应步骤；本地通过不能替代远端CI结果。之后从另一目录 clone 并按 docs/DEVELOPMENT.md 锁定构建，可验证没有遗漏本机文件。

发布页标注离线内部Alpha、Windows x64/1.20.1/Java17已验证组合、CPU预算未达和干净Windows待验。许可证由所有者决定，已有第三方素材/fixtures的来源说明要保留；没有选择许可证不能宣称已按MIT等授权。

## 更新代码

首次上传结束后的持续开发采用 [Git 工作流程](GIT-WORKFLOW.md)。共享工作区只暂存本人具体路径；上面的完整交付 `git add -A` 仅适用于已确认归属的首次整体集成，不是日常默认操作。

~~~powershell
git status --short
git add -- '本次负责的具体文件或目录'
git diff --cached --stat
git diff --cached --check
node scripts/git-doctor.mjs --check --staged
git commit -m "描述这次具体变化"
git push
~~~

参考：[GitHub官方导入已有本地仓库说明](https://docs.github.com/en/migrations/importing-source-code/using-the-command-line-to-import-source-code/adding-locally-hosted-code-to-github)。
