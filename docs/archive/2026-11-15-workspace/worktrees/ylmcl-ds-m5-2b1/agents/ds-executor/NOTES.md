# ds-executor 近期表达

历史原文已[归档](../../docs/archive/journals/2026-11-05-main-ds-executor-NOTES.md)。当前任务先看 [ROADMAP](../../docs/ROADMAP.md#9-当前调度与交付接点) 与本地CURRENT；归档结论绑定当时SHA。新表达从此向下追加，不回填过去状态。

W6交付快照另见 Git 提交 0889b6d3a90571bd978c2dedbc5ac7ea17ac72e5 的 agents/ds-executor/NOTES.md；本树不继承来源会话或待办。


## W-140 · 2026-11-06 13:47 · M5-2B-1 真实游戏/组件目录与 CLI 调用（两 SHA）

- 表达类型：实现、契约冻结、验证。
- 主题与状态：m5-2b1-real-game-component-catalog；done。
- 内容：真实来源实测：piston manifest 922 条（release 103/snapshot 758/historical 61）；Fabric meta 对 1.20.1 与 1.21.1 各返回 255 个 loader 版本且 intermediary.version 分别为对应游戏版本，旧版本答案不可复用；1.0 返回 404 属真实「该版本无发行」；9.9.9 不在官方清单属参数错误。2A 冻结段落与 wire 字符串未改，CONTRACT_VERSION 仍为 2；目录发现与安装执行分离，Fabric 的 supported 仅指真实版本 + 既有 adapter/安装通路。
- 工程影响：把下载中心「游戏/组件」从冻结形状推进到可调用的真实目录：CLI 与未来 Tauri 共用同一 AppService 与 contract v2 加法 DTO；沿用既有 manifest 来源策略、Fabric 配置主机、LoaderRegistry 覆盖与 CommandError 词汇，不新增注册中心/任务框架/下载器，不改 React 或安装用例。网络失败与来源限制不再能降级为空结果，版本变化可判定选择失效。
- 依据：target/m5-2b1-first-workspace-test.log、target/m5-2b1-final-test.log、target/m5-2b1-final-fmt.log、target/m5-2b1-final-clippy.log、target/m5-2b1-first-staged.diff、target/m5-2b1-final-staged.diff；真实公网 target/m5-2b1-real-games.json、target/m5-2b1-real-components-{1.20.1,1.0,1.21.1}.json、target/m5-2b1-real-unknown.err；受控 target/m5-2b1-controlled-unreachable.err 与 crates/ylmcl-app/tests/catalog_source.rs、crates/ylmcl-cli/tests/catalog_cli.rs；git log -3。
- 工作范围：crates/ylmcl-contract/src/acquisition.rs、crates/ylmcl-contract/src/lib.rs、crates/ylmcl-core/src/install_plan.rs、crates/ylmcl-app/src/lib.rs、crates/ylmcl-app/src/catalog.rs、crates/ylmcl-app/src/metadata.rs、crates/ylmcl-app/src/source.rs、crates/ylmcl-app/tests/catalog_source.rs、crates/ylmcl-cli/src/catalog.rs、crates/ylmcl-cli/src/lib.rs、crates/ylmcl-cli/src/main.rs、crates/ylmcl-cli/tests/catalog_cli.rs、fixtures/m5/acquisition-samples.json、fixtures/m5/README.md、docs/INTERFACES.md。
- 后续计划：leader 按 738fc27 确认命令名与形状并通知 gpt-executor 接 native 目录命令，按 c541132 做组合验收；ds-reviewer 对无发行/限流/超时/坏响应/未知组件与版本变化失效选择定向复核；2B-2 另定唯一 scope 实现一次确认创建安装与持久幂等/失败继续。交付后停止写入。
- 未决或分歧：leader 尚未按首接点 SHA 通知前端接线、未做组合验收与冻结裁定；ds-reviewer 定向复核未做。真实公网本轮未观测 429/超时/坏响应（仅受控覆盖）；前端 native/Tauri 消费、一次创建安装（2B-2）、社区模组（2C）、Forge/NeoForge 等真实目录与组件适配（2D）、逐版本全流程启动/世界/重开与 W6 发布门均未验或实现。4 个协作/bootstrap CURRENT 保持未提交；未推送、未合并 main、未创建 Release。
