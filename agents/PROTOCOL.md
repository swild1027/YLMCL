# 协作协议

适用四身份；当前方向只在 [ROADMAP](../docs/ROADMAP.md)，权限只在 [GIT](GIT.md)。工具是本地协作约束，不是强制OS权限或跨机器锁。

## 1. 信息各有一个用途

- 用户新决定：授权和预期；README的H索引保留其来源。
- ROADMAP：现况、阶段、共同安排；专项计划仅细化语义/依赖，不另维护状态。
- PROJECT.json：机器入口和角色允许范围，不复制进度表。
- CURRENT.json：该身份在该树的任务/session/revision/交接，不是全仓事实。
- LOG/NOTES：近期索引和本人表达；日期报告：绑定SHA的验证证据；archive：历史追溯。

## 2. 接手与认领

先START-HERE、brief、真实HEAD/diff、任务授权/归属，再准备本人分支与独立worktree。新树在workspaces/；有必要未提交输入先plan/bootstrap，不能把源session搬成目标权限。

`node agents/coord.mjs claim ROLE --expect REV`

保存返回session及新revision。已有活动session只可用本人旧token续作。替换需明确授权且确认前任停止：`takeover ROLE --expect REV --previous OLD_ID --previous-stopped --reason TEXT`。仅时间、PID或无响应不能证明已停止；无法确认则只读推进无冲突部分。旧token不得复用新token冒充。

无登记不证明无写入者；未知归属改动保留。发现旧CURRENT与新交付冲突，先查ROADMAP列出的实际树/提交，不按旧待办重做。

## 3. 调度必须可见

主控分发或改变顺序/边界默认更新工作区ROADMAP对应包：现状、唯一owner、下一步、scope、并行/等待、输入/交付SHA。不需长步骤；逐字指挥卡仍在对话。

能直接和目标会话交流可直接发送、免重复写同一摘要；例外逐对象适用，未直达者仍需可读入口。说明分支/worktree、文档路径/提交和接入方法，不能只写本人未共享树。区分已发送/接收/开工。持久接口决定和完成状态仍更新权威来源。

一个文件同一时段一个实施owner。后端定义wire、前端消费冻结样例；按可验证小提交交SHA；本轮连续包由两端直接交接、质量按明确授权组装候选，绿灯后自动进入已授权的下一里程碑。主控先把关架构、接口语义/归属/兼容与关键接点，再做整包最终接收或处理边界/阻塞，各缺陷回原owner。不得再因leader未确认小SHA停止已明确的消费工作。

本轮连续包开始前leader先明确架构、接口计划、owner、受影响消费者、默认/兼容和验证；关键歧义及时少量沟通，不留到末端组合才发现。确定范围内的小接线不反复审批。本轮连续包内：接口owner在INTERFACES及本人CURRENT发布SHA/变更/验证，消费者记录已接入上游SHA，质量CURRENT记录组合输入/检查/当前里程碑。没有直达会话时用这些可读记录交接；发送/接收/开工依事实区分，不要求用户每个小阶段转发。仅不兼容契约/持久格式、超范围/跨owner争议、数据安全或不可独立推进的阻塞再找leader。详细包内权限见GIT和DOWNLOAD-PACK。

## 4. 检查点与释放

CURRENT保留schema：role/revision/updated_at/baseline_commit、session、task、read_next、working_copy、evidence、handoff。task含id/stage/status/objective/scope、non_goals/completed/next_actions/blockers/dependencies；状态只指本切片，不指已入main。read_next必须存在。

working_copy写归属/路径/是否可构建；evidence区分observed/reported/verified/unverified。verified绑定SHA/工作树、命令/统计/退出码/局限或证据文件。handoff给盘面、可执行下一步、last_log。不存推理过程、秘密、长原始日志或虚构结果。

准备重要写入、接口/范围/失败变化、长检查前后、中断或交接时checkpoint；不空写心跳。patch放target，仅替换允许顶层字段；嵌套对象整体替换，先读最新值。不改role/session/revision，不盲改expect重放旧patch。

`checkpoint ROLE --session ID --expect REV --patch FILE`

收尾：停止会继续写scope的命令 → 更新checkpoint → record → 用最新修订 `release ROLE --session ID --expect REV --patch FILE`。用户游戏/测试窗口按约定处理，不误杀。release只释放本地协作登记，不清源码或产品发布。

## 5. 日志和归档

`record ROLE --session ID --expect REV --entry FILE`。entry含title/changes/findings/conclusion/remaining/next/impact/evidence，可选types；LOG是简短索引，NOTES是本人公开工程表达，不发隐含命令。结论给实际统计，没测写未验。

工具在**同一工作树**锁内取最大W+1、恢复精确前缀追加并更新本身份CURRENT。不同树的锁/日志不自动共享；落笔先核对其他活动树最大号，未提交的新条目撞号只修本人，历史重号保留并用来源SHA+身份定位。H同理；不把本地原子性声称为全局取号保证。

本轮用户授权归档历史：原文/来源SHA/原路径/摘要哈希见archive manifest；旧入口留短跳转，敏感本机标识仅遮蔽并明确记录。保留最近交接和最大W标题，**不重置编号**。归档不改写过去结论；新日志仍只追加，只有后续明确整理任务才能轮转。不自动清理archive/target。

归档清单范围外的链接可能属于旧工作树；按source_commit:source_path查Git。不要为修旧报告链接重新读全历史或把已结束步骤派回来。当前入口优先明确main、候选、证据限制和实际下一步，禁止多个同级“最新状态”。

## 6. 协调异常

工具短锁 `.coord.lock` 不按超时接管；崩溃时先确认原协调命令停止，再只移除确切遗留锁。pending `.coord-record.json` 恢复按捕获前缀补齐；发现外来追加冲突就保留日志/恢复记录并报告，不能删除pending假装成功。

session、revision、scope能防遵循本协议的旧快照覆盖，不能阻止外部编辑器；跨树/机器交接须交代码、diff、状态及提交，不能只复制聊天或token。缺少未落盘内容就明确缺口。

## 7. 验收与表达

owner交SHA、范围、接口/迁移、命令/统计、未验和剩余dirty归属；质量给fixed/partial/unverified及依据；leader裁定组合/方向，不把本人修补当独立审查。

测试/构建、真实窗口、真实授权、实际任务、进入世界分别报告，后续改代码重新绑定证据。三项自检：耦合方向、状态/资源唯一所有者、重复规则/序列化。没有新授权不自动加全局审核。

自检：`node agents/coord.mjs check`；工具回归：`node --test agents/coord.test.mjs`。历史v1原文见 [归档](../docs/archive/governance/2026-11-05-main-PROTOCOL.md)。
