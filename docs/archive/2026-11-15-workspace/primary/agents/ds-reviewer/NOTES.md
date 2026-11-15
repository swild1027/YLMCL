# ds-reviewer 近期表达

历史原文已[归档](../../docs/archive/journals/2026-11-05-main-ds-reviewer-NOTES.md)。当前任务先看 [ROADMAP](../../docs/ROADMAP.md#9-当前调度与交付接点) 与本地CURRENT；归档结论绑定当时SHA。新表达从此向下追加，不回填过去状态。


## W-156 · 2026-11-08 21:10 · LittleSkin 与整合包兼容首批只读验收表

- 表达类型：准备、验证。
- 主题与状态：review-littleskin-modpack-first-batch-2026-11-08；in_progress。
- 内容：基线 a885ce6 中 LittleSkin 仅前端演示账号，无真实 Yggdrasil 登录、角色持久化与 authlib-injector 获取/注入；core 只有 littleskin 身份与 javaagent 参数位。mrpack 对 env.client=unsupported 静默排除，CurseForge 文件列表过滤 isServerPack，均无服务端包专门提示；来源受限与 target_changed 已有。
- 工程影响：为 LittleSkin 与整合包兼容首批提供可判定、可绑定 SHA 的验收基线，不改变产品状态。
- 依据：git HEAD a885ce6；AccountDialog.tsx:23-28,64-66；core/arguments.rs:54-56,325-335；core/modrinth.rs:178-191；app/curseforge.rs:256-267,583-594；docs/INTERFACES.md:193-194；docs/DOWNLOAD-PACK-ACCEPTANCE.md:46-48。
- 工作范围：agents/ds-reviewer/、target/review-probes/。
- 后续计划：收到明确候选 SHA 后，在独立 review worktree 组装并逐行复现，缺陷回唯一 owner。
- 未决或分歧：候选 SHA 未提供；LittleSkin 真实账号与联机服务器需用户现场配合；共享/隔离布局下 mrpack 导入仍属已知缺口。


## W-158 · 2026-11-08 21:39 · 候选 010cadd 本地/在线整合包导入只读核查

- 表达类型：审查、准备。
- 主题与状态：review-littleskin-modpack-first-batch-2026-11-08；in_progress。
- 内容：本地导入按 zip 内 modrinth.index.json / manifest.json 判定 Modrinth 或 CurseForge；CF 必需文件在 prepare 内批量解析后才建实例，受限/缺失在建实例前返回，不留半成品。在线 Modrinth/CF 仍走各自入口，CF 先 resolve class 4471 .zip 再复用本地导入；Api 按值传递是所有权调整。受限文件缺 SHA 为 not_adapted，不可用/服务端包落 source_restricted。
- 工程影响：为 PACK-AUTH 首批提供不绑定实现的只读核查结论，避免把测试绿灯或目录识别当作组合支持。
- 依据：git diff a885ce6..010cadd -- crates/；010cadd:modpack.rs:30-135；curseforge/pack.rs:97-200；curseforge.rs:664-689；leader 消息 2026-11-08T13:32:51Z（app 185/185、ZIP 3/3，未独立复跑）。
- 工作范围：agents/ds-reviewer/、target/review-probes/。
- 后续计划：收到前端 SHA 后在独立 review worktree 组装 010cadd + 前端，补跑 app/zip 检查并做导入/受限/安装组合验收，逐项标出真实下载与进世界是否完成。
- 未决或分歧：前端 SHA 未提供；真实 CurseForge key、真实包与进世界环境待组合验收；移除 Api::fixture 后离线覆盖变弱。


## W-159 · 2026-11-08 23:04 · LittleSkin 核心候选 e0aeb7f 只读复核

- 表达类型：审查、验证。
- 主题与状态：review-littleskin-modpack-first-batch-2026-11-08；in_progress。
- 内容：密码只在 StartLittleSkinRequest 请求体，无 Serialize/Debug、不落盘、错误不回显；accessToken+clientToken 经 CredentialStore/DPAPI 加密，测试验证密文不含明文；角色绑定有单/多角色流程、attempt id、5 分钟与 generation 守卫、UUID/name 校验；刷新 validate→401/403 转 refresh 并标 needs_reauth；core 仅在无既有 authlib 时追加 -javaagent，1.2.8 jar 实测 SHA-256 与常量一致；三类调试输出均脱敏 token。
- 工程影响：为首批 PACK-AUTH 提供独立于实现的只读安全与语义结论，防止把静态成立或哈希通过当作真实登录/联机验收。
- 依据：git show e0aeb7f --stat；littleskin.rs:55-110；auth_service.rs:306-460,571-610；core/arguments.rs:325-337；curl HEAD 与 SHA-256=9c7f4343e6c82034958ffb48c14a2cb0c85928be7283103ce17da00c6d5a7b10；patch-id ea34a234… 证明前端 2f0666a 与 bed6524 等价。
- 工作范围：agents/ds-reviewer/、target/review-probes/。
- 后续计划：按 leader 明确组合 SHA 建独立 review worktree，复跑 app/zip 与导入组合验收，并保持真实账号项未验。
- 未决或分歧：组合 SHA 未明确；e0aeb7f 与 4a2702a 待选；真实 LittleSkin 账号与联机服务器需用户现场配合，不索取密码。
