# 按身份接手

固定身份：leader / ds-executor / ds-reviewer / gpt-executor。新会话、替换、返回或压缩后都按此入口，不靠旧记忆写入。

## 三步恢复

1. 在实际工作树运行 `node agents/coord.mjs brief <身份>`，查看方向、权威入口、本地会话/修订、任务和真实 HEAD/diff。默认摘要；确需历史详情用 `--full` 或精读对应 CURRENT。
2. 读 [ROADMAP §2](../docs/ROADMAP.md#2-当前基线) 与 [§9](../docs/ROADMAP.md#9-当前调度与交付接点)。**main 与候选分开；根树中的其他身份仍可能是旧M1快照。先找实际工作树，不按旧CURRENT重做。**
3. 只查本切片的接口/证据；能说明“现在是什么、我做什么、下一步、边界、等谁、哪些未验”后，按 [PROTOCOL](PROTOCOL.md) 认领，按 [GIT](GIT.md) 完成独立分支/worktree门禁再写。

brief中的messages是所有worktree共用的临时交流。`node agents/comm.mjs read <身份>`取信并标已读；等待依赖时先查消息和真实提交，不按旧CURRENT空等。没有API直达时不承诺自动唤醒外部应用。

执行团队按长包自行协调，不向主控例行汇报或逐节点请求确认；三方无法解决的原则/协调冲突经人类召回主控，整包最后集中终验。`all`仅发执行团队。

## 工作树

- 权威主树为仓库根目录；并行树在 `workspaces/`。用 `git worktree list --porcelain` 核对实际位置，不凭聊天中的旧绝对路径。
- linked tree 仅带已提交基线；源有必要未提交输入时先主控确认，再 plan/bootstrap。源/目标须同HEAD且目标干净，活动session不会变成目标写权限。
- 迁移现况和当前交付位置都见 ROADMAP §9；[旧迁移通知](../WORKSPACE-NOTICE.md) 只作入口。没有完成接入，不把新目录中的旧计划当最新任务。

## 遇到不一致

- 用户新决定规定预期；真实代码/提交/运行结果规定实际。日期报告是绑定旧SHA的证据，不自动是当前缺陷。
- 活动session非本人：只读核对；不能仅凭时间或PID替换。确认停止后才takeover，不复制别人的token。
- 写入/协调失败先保留现场；不reset、stash、删除锁或复制旧CURRENT硬覆盖。恢复命令在PROTOCOL。
- 自检 `node agents/coord.mjs check`；工具测试 `node --test agents/coord.test.mjs`，不等于产品验收。

结束：留下精简CURRENT、对应证据和未提交归属，record追加本轮索引，再release。查历史先从 [索引](README.md) 定位，不通读所有日志。
