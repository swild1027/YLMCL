# M4 / W5 前端发布证据报告（2026-11-04）

性质：gpt-executor 在 W5 波次交付的前端/壳证据与决定记录。**本报告绑定冻结候选**，不代表整个工作树已冻结；发布门未全部关闭，因此整体结论是“功能完成，发布验收未完成”，不是“可发布 Beta”。

## 1. 候选与冻结边界

| 项 | 值 |
| --- | --- |
| 生产源码指纹 | `1d59739428a7d503b337bbb9bb01d7068323eccbba4e1e94c8eaaea8fc541a75`（152 个生产文件，采样前后一致） |
| native release | `e9b7ba44aad65e0244226cba5de912f1636ac66032560788508d1b121684dba1`（13,624,320 bytes） |
| CLI release | `fec10f7a561d711a9ed56fdf110d46a7bd19800a0cea3d07ceaef3bacf3a624d`（10,636,288 bytes，构建时间 2026-11-04 14:21:43 +08:00） |
| 环境 | AMD Ryzen 9 9955HX3D / 32 逻辑处理器 / Windows 11 家庭版 中文版 / WebView2 156.0.4314.58 |
| 完整性 | 工作区 exe 为 Low；按既有口径把相同字节暂存到 `%LOCALAPPDATA%\YLMCL\dev-builds\`，运行时实测 RID 8192；CLI 暂存于 `dev-builds\cli-fec10f7a…\` |

**冻结边界**：以上证据采集期间生产指纹一致。采集结束后，后端开始 M4-4B 契约编辑（`InstanceSummary` / `CreateInstanceRequest` 出现 `isolation_policy`）。同一工作树随后变为 153 个生产文件、指纹 `cfbcb87d…`，与本报告候选不同；不得把本报告结论迁到新工作树。CLI 的 `fec10f7a` 产物是编辑前的构建，本轮未在新契约上重建。

## 2. 已通过的前端证据

| 项 | 结果 | 证据 |
| --- | --- | --- |
| W4/M4-4 接入 | 安装器 Java/SHA-1、组件声明/清除、`.mrpack` 导入、`installer_step` 展示全部接入 | `frontend/docs/2026-11-03-m3-w0-display-gap.md` §14，W-114 |
| 组件声明真实命令 | 隔离数据上声明 `forge 47.2.0` 后组件更新、`install_revision` 仍为 0；清除后只剩 `game`，再声明成功 | `frontend/test-results/w4-ui/20261104T062209Z/checks.json` |
| 真实实例展示 | m3-e2e：Forge 1.20.1（修订 3）、NeoForge 21.1.265（修订 2）、1.8.9（修订 1）；m4-e2e：FO 5.4.1（fabric 0.14.23，修订 1） | `frontend/test-results/r2-w5/20261104T063006Z/real-instances/`；数据散列前后不变 |
| 启动 | 冷 profile/data 中位 1228ms；暖启动中位 1207ms | `r2-w5/.../startup-{cold,warm}-*/startup.json` |
| 空闲 CPU/内存 | 三次单核 0.5383 / 0.6674 / 0.3827%，中位 0.5383%，均 eligible 且 ≤1%；无进程身份丢失 | `r2-w5/.../idle*/cpu.json` |
| 根 workspace 测试 | 502 passed / 0 failed / 1 ignored，EXIT=0 | `r2-w5/.../workspace-test.txt` |
| 前端测试/构建 | 86 passed / 0 failed；`scripts/check.mjs --scope frontend` EXIT=0 | W-114 |
| 壳检查 | fmt/clippy EXIT=0；`--lib` 4 passed（1 个环境用例跳过）；`account_verification` 2 passed | W-114 |

## 3. 真实游戏路径（未完成，不冒充可玩）

已有后端/CLI 证据（非本轮新启动）：

- Forge 1.20.1：60.271s 后被超时终止，游戏日志已加载资源管理器、OpenAL 与全部原版 atlas，`state=terminated / reason=timeout`；未自然退出，未进入世界。`target/m3-e2e/launch-1201.log` 与实例会话日志。
- NeoForge 21.1.265：60.258s 后同样超时终止，资源/声音/atlas 已加载；未进入世界。`target/m3-e2e/launch-1211.log`。
- 1.8.9：以 Java 21 显式启动被拒绝（本机无 Java 8），仍是开放项。
- FO 5.4.1：未启动；Fabric remap 失败待集中处理。

**决定**：没有在无人值守状态下自动操作游戏窗口进入世界。原因：世界入口需要交互输入，自动化不可靠且可能留下未保存世界或悬挂进程；spawn/标题资源加载也不能当可玩性证据。真实“标题→世界→自然退出→重开”保留给用户授权后的人工实测。

## 4. 本轮自主决定

1. 冻结候选后再出报告：后端中途修改契约时，不追着新工作树重跑并混用结论；新树需重新冻结候选与全部构建。
2. W4 真实窗口使用原始 `target/m3-e2e` / `target/m4-e2e` 只读读取，并逐文件核对散列前后一致；没有复制 4GB 级数据，也没有写入他人实例。
3. 组件声明/清除只在隔离副本 `target/w4-ui-data` 上执行，不碰真实实例。
4. 不为了“W5 结束”关闭 R1/R3：没有账号授权、干净 Windows 或第二用户环境，就不写通过。
5. 不修改后端 `crates/`、contract 或安装语义；M4-4B 的 `isolation_policy` 属后端 owner，本报告只记录其造成的工作树漂移。
6. 壳的 startup 诊断用例在本机因文件替换 `os error 5` 失败，保持“环境受限”记录，不用跳过冒充全量通过。

## 5. 仍未关闭的发布门

- **R1 在线与会话**：需账号授权与验证服务器；未执行。
- **R2 剩余**：OS 冷缓存口径、受控负载、安装/账号/游戏后长时资源；本次只有空数据三次样本。
- **R3 干净 Windows / 第二用户 DPAPI**：无环境。
- **真实全链**：Forge/NeoForge/FO 标题→世界→自然退出→重开；1.8.9 需 Java 8。
- **Fabric remap**：0.14.23 与 0.20.1 写失败，集中处理。
- **M4-4B 契约**：`isolation_policy` 正在加入；导入预览/冲突、修订历史/回滚、用户文件归属与快照步骤（`frontend/docs` §15）仍缺。

## 6. 结论与下一步

- 前端与壳在冻结候选上已完成可验证的 W5 部分：真实 Forge/NeoForge/FO 实例统一展示、启动/空闲基线、全量测试与构建、Medium 产物散列。
- 整体不称“可发布 Beta”；按计划口径为“M4 功能完成，发布验收未完成”。
- 新候选冻结后需要：重跑根/前端/壳测试与 native/CLI 构建；用新指纹重做启动/空闲样本；补真实游戏全链、R1、R3 与 M4-4B 前端接入。

## 7. 证据索引

- `frontend/test-results/r2-w5/20261104T063006Z/`：`candidate-{before,after,later}.json`、`startup-cold-*/`、`startup-warm-*/`、`idle*/`、`real-instances/`、`rounds-summary.json`、`workspace-test.txt`。
- `frontend/test-results/w4-ui/20261104T062209Z/`：W4 命令与页面证据。
- `frontend/NATIVE-PERFORMANCE.md`：启动与 CPU/内存口径。
- `frontend/docs/2026-11-03-m3-w0-display-gap.md` §14-§15：W4 接入与剩余契约。
- `agents/LOG.md` W-114/W-115、本人 `NOTES.md`：本轮记录。
