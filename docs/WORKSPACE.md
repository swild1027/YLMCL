# 工作区整理和 GitHub 源码

## 主仓保留什么

| 位置 | 内容 |
| --- | --- |
| `crates/`、`desktop-gpui/`、`frontend/`、`server-suite-ui/` | 产品源码、原创素材、测试源码与锁文件 |
| `desktop-gpui/examples/ui-replay.rs`、`desktop-gpui/src/replay/`、`scripts/gpui/` | [YLMCL 原创桌面 UI 回放测试器](GPUI-UI-REPLAY.md)的入口、实际控件驱动、配套脚本 |
| `server-adapters/`、`server-permissions/`、`scripts/`、`.github/` | 适配器源码、构建配方、维护入口及自动检查 |
| `fixtures/`、`docs/`、`agents/` | 测试需要的固定输入、资料来源、当前文档与交接；一次性跑分原始报告查[历史索引](archive/README.md#下载引擎历史报告) |

安装好的工具和 SDK、浏览器包、外部插件副本、签名私钥、真实实例、存档和本机 QA 资料都不属于主仓。项目专用的便携下载集中在**仓外一个目录**（本机 `<workspace>\tools`），按工具名和版本分子目录，留来源和摘要；不迁移系统级安装、Codex 技能或其他项目的共用缓存。Cargo、pnpm 和 Playwright 优先沿用各自依赖解析和锁定流程，不复制已安装目录到源码树。

## GitHub 源码目录

从**已提交的快照**生成；目标父目录须已存在，目标目录须不存在并位于仓外：

~~~powershell
pwsh -NoProfile -File scripts/export-github-source.ps1 -Revision HEAD -Destination ../../publish/github-main
~~~

以输出的提交和目录为准审阅。不要复制整个开发工作区，也不要把源仓的 `.git` 拷进去。快照保留实际产品使用的封面、皮肤、图标、背景、主题及 UI 测试器，不为缩减文件而改变界面。旧版的设计样稿和只用于报告的截图回到 [Git 历史](archive/README.md#历史界面样稿和截图)，不注入产品构建。

快照也保留依赖锁、归属说明与合成测试样本，按 [.gitattributes](../.gitattributes) 排除可重新下载的真实测试整合包和已退役的 Forge 探针 JAR；不包含未提交文件、本机工具或缓存。运行套件直接内嵌的 YLMCL JVM 适配器保留构建用 JAR 和[原始构建配方](../server-adapters/jvm/README.md)。本次没有核准随产品分发的第三方素材；公开前请核对[封面来源](../frontend/src/assets/covers/SOURCES.md)、[Minecraft 素材来源](../frontend/public/minecraft/SOURCES.md)、其他三方图片与项目许可证。

源码目录与**含历史推送**不同：在本地旧仓直接推送 `main` 会携带祖先提交，`export-ignore` 不会清理 Git 历史。已有远端历史时，应在单独的发布 checkout 核对变更和祖先，不要默认覆盖远端。如果需要无本地历史的首次发布，可以从审过的快照单独初始化；这不等于授权推送。

普通构建不用下载该测试整合包。仓库的 Rust 测试入口按 [M4 来源清单](../fixtures/m4/sources.json)按需下载并校验它；直接运行 M4 测试前可先执行 `node scripts/prepare-test-fixtures.mjs`。已经有同版样本则只核对摘要，不联网。为旧 Forge 回归构建探针时，使用[它自己的配方](../server-adapters/forge-1.20.1/README.md)。

## 定期清理

每周或结束一轮验收后先关掉相关构建和测试进程。先预览，确认只列出当前工作树的可重建项，再执行：

~~~powershell
node scripts/workspace-hygiene.mjs --current --older-than-days 7
node scripts/workspace-hygiene.mjs --current --older-than-days 7 --apply
~~~

需要保留的 JUnit、日志或回放证据先放仓外；只有确认测试临时数据不再需要，才在两条命令上都加 `--include-test-output`。冷清理可将天数改成 0；下次需安装前端依赖、重新编译。年龄按产物内最后修改项，而不是仅看外层目录。脚本不清理源码、凭证、存档、外部 Cargo/浏览器缓存、Git 对象与分支；默认不会跨入另一目录的链接。唯一例外是 pnpm 依赖内可删除链接本身，不沿链接清理目标。

省略 `--current` 可盘点 Git 登记的关联工作树；对这些工作树使用 `--apply` 时，仅清已合入 `main` 的干净关联树的到期工件，不退役工作树。要退役旧版本，先核对 HEAD 确实是当前 `main` 的祖先、没有未提交或独有的忽略数据、未被任务占用，再用不带 `--force` 的 `git worktree remove <路径>`。混放手稿、服主材料或验收数据的目录不做整目录清理；外部 Cargo 构建目录由其所有者确认后用对应 Cargo 清理入口处理。
