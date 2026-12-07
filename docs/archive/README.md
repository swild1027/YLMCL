# 历史资料在 Git 中

旧的交接副本、阶段验收和设计稿已从当前源码树移除。Git 基线为 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a（本地标签 archive/engineering-before-layout-20261202），历史原件、来源清单和哈希都在该提交里。普通构建不读取它们。

从完整克隆中查看单个文件，或导出到工作树以外的目录：

~~~sh
git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/README.md
git archive --format=zip -o ../ylmcl-engineering-history.zip 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a docs/archive
node scripts/check-context.mjs --historical
~~~

浅克隆或无 .git 的源码 ZIP 仍可构建当前产品，查历史资料需包含上述提交的 Git 仓库。

## 当前文档仍引用的历史原件

<a id="history-4860b10f3d"></a>
- 2026-11-15-workspace/README.md：
  `git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/2026-11-15-workspace/README.md`

<a id="history-1498229b71"></a>
- 2026-11-15-workspace/candidate/docs/DOWNLOAD-ENGINE-VALIDATION.md：
  `git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/2026-11-15-workspace/candidate/docs/DOWNLOAD-ENGINE-VALIDATION.md`

<a id="history-627a115d75"></a>
- 2026-11-15-workspace/candidate/docs/DOWNLOAD-PACK-ACCEPTANCE.md：
  `git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/2026-11-15-workspace/candidate/docs/DOWNLOAD-PACK-ACCEPTANCE.md`

<a id="history-438ef514b4"></a>
- 2026-11-15-workspace/candidate/docs/JAVA-MANAGEMENT.md：
  `git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/2026-11-15-workspace/candidate/docs/JAVA-MANAGEMENT.md`

<a id="history-2892e4cb5b"></a>
- 2026-11-15-workspace/candidate/docs/LOCAL-VERSIONS-PACK-ACCEPTANCE.md：
  `git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/2026-11-15-workspace/candidate/docs/LOCAL-VERSIONS-PACK-ACCEPTANCE.md`

<a id="history-5e8dec9d52"></a>
- 2026-11-15-workspace/candidate/docs/NATIVE-COMPATIBILITY.md：
  `git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/2026-11-15-workspace/candidate/docs/NATIVE-COMPATIBILITY.md`

<a id="history-7bff262859"></a>
- 2026-11-15-workspace/candidate/docs/RELEASE-V0.1.0.md：
  `git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/2026-11-15-workspace/candidate/docs/RELEASE-V0.1.0.md`

<a id="history-729d8dd317"></a>
- 2026-11-15-workspace/candidate/frontend/NATIVE-PERFORMANCE.md：
  `git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/2026-11-15-workspace/candidate/frontend/NATIVE-PERFORMANCE.md`

<a id="history-eae3c71fb5"></a>
- 2026-11-15-workspace/candidate/scripts/workspace-hygiene.mjs.txt：
  `git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/2026-11-15-workspace/candidate/scripts/workspace-hygiene.mjs.txt`

<a id="history-0eae60967b"></a>
- 2026-11-15-workspace/manifest.json：
  `git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/2026-11-15-workspace/manifest.json`

<a id="history-6d4a52f557"></a>
- verification/CODE-REVIEW-2026-11-16.md：
  `git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:docs/archive/verification/CODE-REVIEW-2026-11-16.md`

## 2026-12-07 智能体上下文基线

完整指令、失败原件、上一份桌面交接和架构资料保存在本地 Git 提交 `8ebb5033898a57a1b3991d2789e420207c2532e6`。原件的当前路径与提交内路径相同，无需引入归档副本。

~~~sh
git show 8ebb5033898a57a1b3991d2789e420207c2532e6:agents/FAILURES.md
git show 8ebb5033898a57a1b3991d2789e420207c2532e6:docs/ARCHITECTURE-REPORT.md
~~~

它们是历史证据和研究，不是当前指令。独立 checkout 的常规构建不读取它们。

## 下载引擎历史报告

`fixtures/download-engine/` 下的 16 份旧跑分、冷启动与对照验证 JSON 已退出当前树。它们是输出，不是运行测试的输入；复现脚本仍保留在 `scripts/download-engine/`。完整原件可从整理前的提交读取或向仓外导出：

~~~sh
git ls-tree -r --name-only 9835e29bc6e070c0bbfb235360745b0e1ba30b9a fixtures/download-engine/
git archive --format=zip -o ../ylmcl-download-engine-history.zip 9835e29bc6e070c0bbfb235360745b0e1ba30b9a fixtures/download-engine/
~~~

## 历史界面样稿和截图

早期客户端、服主台的独立 HTML 提案和诊断前截图不是启动器运行时资源。保留产品封面、皮肤、图标与背景原件；以下旧样稿、脚本、样图及其目录结构可以从整理前提交导出。样稿需要引用的源素材也从同一提交导出，避免和现版错配。

~~~sh
git archive --format=zip -o ../ylmcl-historical-ui.zip 9835e29bc6e070c0bbfb235360745b0e1ba30b9a docs/design docs/research/client-diagnostics-before.png frontend/src/assets
~~~
