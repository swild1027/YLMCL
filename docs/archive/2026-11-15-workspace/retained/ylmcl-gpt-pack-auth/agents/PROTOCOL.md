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

一个文件同一时段一个实施owner。主控先确定架构、接口与边界；后端定义wire，前端直接消费明确SHA，质量并行组装候选，缺陷回原owner。验收决定接收，不决定无关工作的开工；只在真实依赖缺失或关键语义冲突时暂停受影响路径。不因leader未确认小SHA停工，也不把阶段红灯扩成全员串行等待。

Greenfield不维护本软件旧格式。自有wire/schema可直接更新，owner同步当前消费者和必要样例即可，不因“可能有老用户”另加审批/迁移层。owner先与受影响执行者协商，质量协调边界与证据；接口owner在INTERFACES/本人CURRENT给SHA，消费者记已消费SHA，质量记候选输入与检查，不重复抄整段历史。

主控只在开始时下发长流程、职责/接口方向、关键节点与完成条件，最后做整包验收；不驻场轮询、不接例行进度、不逐节点复审。关键节点是三方自检查点：接口可消费→玩家流程可用→整包可验，各方自行确认并继续。普通疑问、工具环境、局部bug、机械冲突和已授权格式演进都先在三方解决，不调用主控会话/API、不每个阶段向leader报一遍。

三方讨论/尝试后仍不能决定，且涉及协调僵局、原则/架构冲突或必须改变既定范围，才向人类给一份摘要：争点、已尝试、备选影响、需决定事项。由人类召回主控；只暂停相关路径，其他工作继续。整包准备好时由质量整合一次验收包（输入SHA、功能结果、相关检查和未验项）留在工作区，通知人类安排主控最终验收。

临时想法/提问/提交通知用`comm.mjs send FROM TO|all "内容"`；all仅执行团队，不抄送leader。`read ROLE`取信，`peek ROLE`只看不标读。消息放Git common dir的`agent-chat/`，跨worktree立即可见，不入Git，不需要scope/session或主控转发。显式给leader的本地队列只留整包验收摘要或待人类召回的问题，不作为实时呼叫。每次send/read清理已读超过24小时的消息；未读保留。取信只代表读到，不等于同意或已执行。开始、接口交付前和等待时读取，持久结论回权威文档；不发秘密，不承诺自动唤醒外部应用。

## 4. 检查点与释放

CURRENT保留schema：role/revision/updated_at/baseline_commit、session、task、read_next、working_copy、evidence、handoff。task含id/stage/status/objective/scope、non_goals/completed/next_actions/blockers/dependencies；状态只指本切片，不指已入main。read_next必须存在。

working_copy写归属/路径/是否可构建；evidence区分observed/reported/verified/unverified。verified绑定SHA/工作树、命令/统计/退出码/局限或证据文件。handoff给盘面、可执行下一步、last_log。不存推理过程、秘密、长原始日志或虚构结果。

仅在任务/范围/接口或阻塞变化、中断交接、收尾时checkpoint；普通编辑、每个小提交和例行检查不反复登记。保持同一并行主线的worktree与session，不为小改动重建整套门禁。patch放target；不改role/session/revision，不盲改expect覆盖新状态。

`checkpoint ROLE --session ID --expect REV --patch FILE`

收尾：停止会继续写scope的命令 → 更新checkpoint → record → 用最新修订 `release ROLE --session ID --expect REV --patch FILE`。用户游戏/测试窗口按约定处理，不误杀。release只释放本地协作登记，不清源码或产品发布。

## 5. 日志和归档

`record ROLE --session ID --expect REV --entry FILE`。entry含title/changes/findings/conclusion/remaining/next/impact/evidence，可选types；LOG是简短索引，NOTES是本人公开工程表达，不发隐含命令。结论给实际统计，没测写未验。

工具在同一工作树取本地W+1；编号只在该树/来源提交内唯一，不再跨树扫描争抢全局序号。跨树以来源SHA+身份+编号定位，合并保留双方事实，历史编号不重写。H为主控持久决定编号；临时消息不编号、不进LOG。

本轮用户授权归档历史：原文/来源SHA/原路径/摘要哈希见archive manifest；旧入口留短跳转，敏感本机标识仅遮蔽并明确记录。保留最近交接和最大W标题，**不重置编号**。归档不改写过去结论；新日志仍只追加，只有后续明确整理任务才能轮转。不自动清理archive/target。

归档清单范围外的链接可能属于旧工作树；按source_commit:source_path查Git。不要为修旧报告链接重新读全历史或把已结束步骤派回来。当前入口优先明确main、候选、证据限制和实际下一步，禁止多个同级“最新状态”。

## 6. 协调异常

工具短锁 `.coord.lock` 不按超时接管；崩溃时先确认原协调命令停止，再只移除确切遗留锁。pending `.coord-record.json` 恢复按捕获前缀补齐；发现外来追加冲突就保留日志/恢复记录并报告，不能删除pending假装成功。

session、revision、scope能防遵循本协议的旧快照覆盖，不能阻止外部编辑器；跨树/机器交接须交代码、diff、状态及提交，不能只复制聊天或token。缺少未落盘内容就明确缺口。

## 7. 验收与表达

owner交SHA、范围、接口变化、相关检查和未验；质量给行为结论及依据。每轮只补一次精简交接，不给每个小提交写全套报告。leader裁定方向/组合，不把本人修补当独立审查。

按变更影响选检查；旧格式删除时删除仅服务该格式的测试，不能保留虚构兼容需求。外部文件/网络、用户可输入字段、并发任务/取消和普通磁盘失败有实际场景，保留相应边界；可信内部值不层层重复校验。静态源码探针只作线索，不以函数名/测试位置代替行为验收或强制凑闸门数。测试、真实窗口和实际游戏分别报告；没有新变化不重复跑全仓。

自检：`node agents/coord.mjs check`；工具回归：`node --test agents/coord.test.mjs`。历史v1原文见 [归档](../docs/archive/governance/2026-11-05-main-PROTOCOL.md)。
