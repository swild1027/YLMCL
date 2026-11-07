# AI 工程入口

先读 [agents/START-HERE.md](agents/START-HERE.md)，再运行 `node agents/coord.mjs brief <身份>`。身份仅 leader、ds-executor、ds-reviewer、gpt-executor；代号不永久限定模型或职责。

## 只读到能接手

1. [ROADMAP §2](docs/ROADMAP.md#2-当前基线)：main、未合候选、已验证和未验项。
2. [ROADMAP §7/§9](docs/ROADMAP.md#7-当前轮与后续)：当前阶段、owner、边界、依赖和下一步。
3. 本身份 CURRENT.json 与真实 HEAD/diff；仅按需读取证据。旧快照不能重派已交功能。
4. [PROTOCOL](agents/PROTOCOL.md) 管接手/会话/记录；[GIT](agents/GIT.md) 管写入与权限。历史索引在 [agents/README](agents/README.md)，不默认遍历 archive、LOG 或 NOTES 全文。

## 写入与调度

- 写代码、测试、配置或文档前完成 brief/claim、scope、本人分支和独立 worktree；新工作树只放根目录 `workspaces/`。接入/迁移方法见 [Git流程](docs/GIT-WORKFLOW.md)，先 plan/bootstrap，不复制源活动 session 的写权限。
- main 是权威主线，候选有自己的基线/证据，不能把候选测试算给 main。交付须有 owner 提交 SHA；主控在独立集成树接收明确 SHA；本轮DOWNLOAD-PACK另授权执行者接入明确依赖SHA、ds-reviewer组装指定候选（见GIT），共享main仍只由leader最终接收。不覆盖、不 reset/stash/代提交他人改动。
- 主控安排默认更新工作区 ROADMAP；能直达目标会话时可直接发，未直达者仍须可见文件入口。明确已发送/接收/开工，说明基线、范围、并行/等待和交付；逐字指挥卡只在对话给出。
- 主控低频介入：前置下发长流程、边界和关键节点，包内由两执行者与质量自行协调；普通进展/接口/局部修补不直呼主控、不逐节点要确认。三方仍无法解决的协调或原则冲突才给人类一份短摘要，由人类召回主控；整包准备好后由主控最终验收。
- leader 可按用户任务管理全仓本地分支/工作树/集成；推送需用户命令，产品 Release 需单独明确命令。coord release 只释放协作登记。
- 切片验收后即退休工作树和已合并分支，并清理该树构建缓存；每周及新包开工前用 `node scripts/workspace-hygiene.mjs` 补查残留，显式 `--apply` 只清超过 24 小时的干净旧树缓存。不自动删脏树、未合并成果、实例、世界或证据。
- session/revision 拒绝旧会话覆盖；无登记不证明没有外部写入。结束用 checkpoint → record → release，规则详见 PROTOCOL。
- 临时讨论用 `node agents/comm.mjs send <本人> <对方|all> "内容"`，读信用 `read <本人>`；all只广播执行团队，常规消息不抄送leader。跨worktree共用本地消息，不需提交/认领。工作开始、接口提交前和等待依赖时读取；已读24小时后随交流清理，持久结论再写INTERFACES/ROADMAP。

## 工程不变量

- **Greenfield**：没有老用户或本软件旧协议兼容义务。自有schema/wire改动同步当前消费者即可，不另造迁移、双写或旧格式回退；Minecraft历史版本、外部整合包/来源格式兼容仍属产品需求。只为实际用户路径和真实外部边界增加校验；根本不可达的corner case直接删除分支及专用测试，不替换成另一层通用兜底。
- CLI/Tauri 共用 AppService；Rust contract 是 wire 权威；React 仅展示。preview/native 分离，不静默 mock 回退。
- core 规则、storage 事务恢复、download 下载缓存、orchestrator 安装顺序/进程、app 用例与任务；壳仅适配。必要功能内建仍要低耦合、高内聚、单一状态/资源所有者。
- 兼容沿 VersionGraph、LoaderAdapter/Registry 和既有机制演进，不另建注册中心；下载/安装/管理/启动逐项有证据才宣称支持。服务端套件不进默认客户端依赖。
- 保留用户数据、锁文件、fixtures、来源和有效证据；不因忽略就删除 target/test-tmp、实例或世界。密钥、凭据、真实个人信息不进 Git。
- 审查默认只读；实现需任务授权。检查耦合方向、状态/资源所有权、重复规则/序列化，问题回唯一 owner。
- 验证见 [DEVELOPMENT](docs/DEVELOPMENT.md)，使用 --locked；根7 crate测试不覆盖独立Tauri/前端。不削弱断言、改golden或用构建/spawn代替真实业务。
- 验收限制成果接收与完成声明，不是所有后续开发的开工门。真实依赖未定才等待；已知缺陷由owner修，其他独立工作继续。只跑受影响检查，组合验收复用绑定SHA且未被后续改动影响的证据。
- 搜索排除 workspaces、target、node_modules、dist、WebView、.taste-skill；只在明确分配树搜索。长历史只归档不重写事实，整理流程见 PROTOCOL。
