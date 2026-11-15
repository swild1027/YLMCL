# 按身份立即接手

适用触发：用户说“你是 ds-executor / ds-reviewer / gpt-executor / gpt-reviewer”，或旧 agent 返回、上下文压缩后继续、会话中途替换。固定代号代表可交接的工作槽位，不绑定某个模型/会话，也不永久限定职责。

## 第一个动作

在仓库根目录运行（Node ≥22.12，使用现有开发依赖，不安装包）：

```powershell
node agents/coord.mjs brief gpt-reviewer
```

把末尾身份换成用户指定代号。输出同时包含：
- 项目目标/约束与权威文档入口。
- 本身份当前任务、阶段、已知成果、下一步、阻塞、依赖和写入范围。
- 最近交接记录与证据的可信程度。
- 实际 HEAD、分支、未提交路径、快照是否落后，以及本身份是否已被其他会话认领。

首次响应应能简短说明“我是哪个身份、当前做到哪、下一步、边界、尚未确认什么”。不要要求用户重述仓库已有的信息，不先通读全部历史或所有源码。

## 当前共同轮次

当前为 [ROADMAP §7：M3/M4 当前轮](../docs/ROADMAP.md#m3-m4-current-round)：M2 账号功能已验收，后续按 [M3/M4 交付计划](../docs/M3-M4-PLAN.md) 推进少量标准原版/Java、Fabric、Forge/NeoForge 与本地整合包，保持现有 AppService、contract、下载/事务/任务和 Gateway 边界。M1/M2 CPU、干净 Windows、在线与第二用户发布门独立保留。brief 显示本轮安排。旧 CURRENT 可能停在 M2 或上次规划；按本轮计划和真实差异重建后本人认领，不直接重做旧待办。计划发布不代表已开工或确认接收。

## 最小读取顺序

1. 本文件与 brief 输出的 `checkpoint`；CURRENT.json 是当前工作快照，NOTES/LOG 是历史来源。
2. `PROJECT.json` 指向的 ROADMAP 当前基线与正在做的阶段；用户的新指令优先。版本/加载器工作再读 COMPATIBILITY。
3. 本身份 `read_next` 中与当前任务直接有关的证据段落；按 `handoff.last_log` 精确定位共享记录，不整本塞进上下文。
4. `git status --short`，以及 `baseline_commit..HEAD` 和未提交 diff 中与当前 scope 有关的变化。记录可能陈旧；代码反映实际行为，用户/计划规定预期行为，两者冲突需要复核。
5. PROTOCOL 中的认领/交接步骤；准备变更、认领或更新状态时遵守，不把整套规约复制到每条日志。

**所有 AI 开发写入强制执行 [GIT.md](GIT.md) §0：完成 brief/claim、真实 HEAD/diff 核对、本人分支与独立 worktree 后才可写；交付必须由 owner 提交并给出 SHA。没有完成 Git 门禁时只能只读。纯只读审查不建分支；密钥/个人信息不入 Git，产品 release 仍须用户明确命令。**

brief 指出 HEAD 前进时，先判定变更是否影响当前结论；不盲目重做全部历史验证，也不将旧测试数字写成当前认证。target 只有本地辅助证据时，要在持久记录中保留命令/基线/结果。

## 接手后的第一步

确认前任停止、未提交改动归属及授权任务后，用刚读到的 revision 认领。例如初始 revision=1：

```powershell
node agents/coord.mjs claim gpt-reviewer --expect 1
```

保存返回的 `session.id` 和新 revision；它们用于本会话的 checkpoint/record/release。每次写入前重新读取当前修订，不能盲目重试旧 patch。

- 若本身份仍有活跃 session：自己同一会话可用原 token 续作；新/返回会话先只读，按 PROTOCOL 的替换流程处理。
- 没有登记 session 不代表旧 agent 没在工作；本轮初始化的三个其他身份快照均是观察草稿，首次采用要核对。
- 不明归属的未提交文件保持原样，先推进互不冲突的范围；不擅自 reset、stash、清理或提交。
- 若没有明确当前任务，快照会给出等待/依赖；身份声明本身不授权新增功能或扩大路线。

## 可立刻使用的检查

```powershell
node agents/coord.mjs check
node --test agents/coord.test.mjs
```

check 校验四个快照、已登记的写入范围冲突与 W/H 重号；它不代表产品测试或最终验收。没有 Node 时仍可按本流程读取 JSON/文档并只读推进；写协作状态前恢复现有运行环境，不手工绕过会话/修订检查。

## 工作到一半也能交接

进关键步骤前先留下“准备改哪里/为什么/预期证据”，步骤完成后更新 CURRENT；稳定切片、失败、范围变化、协议变化、准备结束时都做 checkpoint。不要只在最后一条对话里保存进度。

结束/让位前：CURRENT 中写清盘面和可执行下一步 → record 写共享日志及本人结构化表达 → release 释放本会话。突然中断则由下个接手者从最后检查点与实际 diff 重建，未落盘的私人上下文不能被恢复或假装存在。
