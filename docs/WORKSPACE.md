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

以输出的提交和目录为准审阅。不要复制整个开发工作区，也不要把源仓的 `.git` 拷进去。该快照保留依赖锁、上游来源清单、归属说明与合成测试样本，按 [.gitattributes](../.gitattributes) 排除 Mojang 原图／字体、PCL/HMCL 等上游封面、Temurin 图片、下载的真实整合包和编译好的适配器 JAR。它不包含未提交文件或本机下载目录。项目自身的许可证由维护者决定，不能用本流程替代公开许可核对。

源码目录与**含历史推送**不同：在本地旧仓直接推送 `main` 会携带祖先提交，`export-ignore` 不会清理 Git 历史。已有远端历史时，应在单独的发布 checkout 核对变更和祖先，不要默认覆盖远端。如果需要无本地历史的首次发布，可以从审过的快照单独初始化；这不等于授权推送。

快照不复制第三方原件来换取开箱即构建。需要构建时，从已校验的本机素材区在独立构建副本中还原所需输入（原有路径已忽略，不要重新提交）：

- Minecraft 皮肤／字体：按[来源和验证配方](../frontend/public/minecraft/SOURCES.md)校验对应 26.2 JAR，再运行项目提取器。
- 封面和 Temurin 图：检查[封面来源](../frontend/src/assets/covers/SOURCES.md)，从维护者核准的素材区还原同版字节；Temurin 的独立再分发授权未在这里确认。
- 整合包样本：按 [M4 来源清单](../fixtures/m4/sources.json)的原始 URL 和 SHA-256 还原测试用包；不要复制安装后的游戏或模组文件。
- 适配器：保留 [JVM 适配器](../server-adapters/jvm/README.md)与[旧 Forge 探针](../server-adapters/forge-1.20.1/README.md)的构建配方；其 JAR 不是源码。

## 定期清理

每周或结束一轮验收后先关掉相关构建和测试进程。先预览，确认只列出当前工作树的可重建项，再执行：

~~~powershell
node scripts/workspace-hygiene.mjs --current --older-than-days 7
node scripts/workspace-hygiene.mjs --current --older-than-days 7 --apply
~~~

需要保留的 JUnit、日志或回放证据先放仓外；只有确认测试临时数据不再需要，才在两条命令上都加 `--include-test-output`。冷清理可将天数改成 0；下次需安装前端依赖、重新编译。年龄按产物内最后修改项，而不是仅看外层目录。脚本不清理源码、凭证、存档、外部 Cargo/浏览器缓存、Git 对象与分支；默认不会跨入另一目录的链接。唯一例外是 pnpm 依赖内可删除链接本身，不沿链接清理目标。

省略 `--current` 可盘点 Git 登记的关联工作树；对这些工作树使用 `--apply` 时，仅清已合入 `main` 的干净关联树的到期工件，不退役工作树。要退役旧版本，先核对 HEAD 确实是当前 `main` 的祖先、没有未提交或独有的忽略数据、未被任务占用，再用不带 `--force` 的 `git worktree remove <路径>`。混放手稿、服主材料或验收数据的目录不做整目录清理；外部 Cargo 构建目录由其所有者确认后用对应 Cargo 清理入口处理。
