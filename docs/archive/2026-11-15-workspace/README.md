# 2026-11-15 工作区治理快照

这里不含现行规则。当前树保留 candidate/ 的历史材料，供失败反例、发布报告和旧版验收引用；[清单](manifest.json)记录这些副本的来源、脱敏和字节摘要。[当轮结果](RESULTS.md)列有工作树去向及本机保留区。

当时的主仓、留存树和退休树快照（primary/、retained/、worktrees/）及**完整清单**已移出当前检出。要查旧角色、认领、日志或当时未提交的材料，使用保存了归档副本的提交，而不是把来源基线当作工作副本：

```sh
git ls-tree -r --name-only 9512bcf64a33441380559dc2c139ab2ddcd3a5d5 -- docs/archive/2026-11-15-workspace
git show 9512bcf64a33441380559dc2c139ab2ddcd3a5d5:docs/archive/2026-11-15-workspace/manifest.json
```

将第二条命令冒号后的路径换成第一条列出的文件即可查原归档内容。未脱敏原件、实例与本机证据未移动。
