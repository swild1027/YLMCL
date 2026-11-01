# AI 工程入口

## 身份触发与无上下文接手

用户说“你是某某某”、中途替换、旧会话返回或压缩后继续时，先读 `agents/START-HERE.md`，运行 `node agents/coord.mjs brief <身份>`。以该身份 CURRENT.json、真实 HEAD/diff 和最新用户决定重建当前任务，再按 PROTOCOL 认领；不按旧记忆直接写入。

四身份可更换模型/会话，当前分工不因代号永久固定。会话 token、revision 和写入 scope 用于防止旧会话/旧快照覆盖；没有登记也不证明没有外部写入者。结束前更新检查点、用 record 追加共享与本人记录、release 释放登记。共同方法由用户本轮授权写在 agents/PROTOCOL.md，执行指挥卡仍只在对话中交给用户。

## 最小阅读集

1. `README.md`：项目定位与公开说明；工程目录、构建与维护入口见 `docs/DEVELOPMENT.md`。
2. `docs/ROADMAP.md` §2、§7：当前基线、M1-0 至 M1-5 的实施顺序与验收目标；其余章节按任务读取。版本/加载器/导入/运行时兼容改动另读 `docs/COMPATIBILITY.md`，不把长期覆盖清单全塞进 M1。
3. `docs/M1-INTEGRATION-2026-10-30.md`：当前集成、验证和剩余门；`docs/ARCHITECTURE.md`：职责与热点。R20/R22 是历史审查快照，按报告追证，不把旧问题自动认作当前缺陷。
4. `agents/START-HERE.md`、本身份 CURRENT.json 与 `agents/README.md` 最新 H 决定；共同接手规约在 PROTOCOL.md。只读取与当前切片有关的 NOTES/日志段落，不默认遍历全部历史。

ROADMAP 是唯一现行计划；日期报告是当时审查快照，历史结论不自动等于当前缺陷。`docs/archive/`、`docs/ENGINEERING.md` 和旧审查按需查证，不进入默认上下文。不要把 `target/`、`node_modules/`、`dist/`、WebView 目录或 `.taste-skill/` 纳入递归源码搜索。

## 职责与边界

- 只有 `ds-executor`、`ds-reviewer`、`gpt-executor`、`gpt-reviewer` 四个固定协作代号。当前 gpt-reviewer 负责架构、方向和最终验收；ds-reviewer 负责局部正确性、故障复现与回归。其余工作按具体切片确定，以最新用户决定为准。
- `agents/server-designer/`、`agents/contract-executor/` 是存量任务来源，不能作为新 agent 或新表达入口。
- CLI/Tauri 共用 app 业务入口；React 展示模型不替代契约 DTO。preview 与 native 明确分离，不静默回退、不以 mock 冒充真实业务。
- 必要功能无需插件化；职责封装、单一状态所有者、可独立维护与验证仍是全功能要求。服务端套件不提前加入客户端默认依赖。
- 全流程兼容沿现有 VersionGraph、LoaderAdapter/LoaderRegistry 演进；新差异落对应来源/格式/安装器/运行时/布局模块，下载、事务与任务机制共享。不另建第二套注册中心，不以解析通过声明下载安装管理启动全流程支持。
- 审查轮记录问题及证据，不顺手修改生产代码。局部问题由质量工作面复核，跨模块边界和最终集成由总体审查裁定。
- 当前执行计划分后端 ds-executor 与前端/Tauri gpt-executor 两条主线，边界见 ROADMAP §7；ds-reviewer 辅助拆分/样本/依赖/质量，不另起第三条路线，gpt-reviewer 统筹与最终验收。

## 改动与验收

- 开始前看 `git status --short` 和最近提交；这是共享工作区，不覆盖、不回退、不代提交其他人的改动。
- 核心规则在 core；事务/恢复在 storage；下载/缓存在 download；安装顺序/natives 在 orchestrator；用例和任务在 app；wire 在 contract；壳仅做适配。具体入口见 `docs/DEVELOPMENT.md`。
- 根 workspace 有 7 个 crate；Tauri 是 `frontend/src-tauri/Cargo.toml` 的独立 workspace。根 `cargo test` 不覆盖原生壳或前端。
- 校验命令见 `docs/DEVELOPMENT.md`；报告分别写 Rust、前端、原生编译、真实窗口与真实业务结果，不用编译代替运行、不用 spawn 代替进入世界。`--locked` 保持依赖可复现。
- 不为测试通过改写 golden、跳过失败或削弱断言；等价迁移测试保留语义与来源。整理目录不引入依赖；后续依赖变更遵守具体任务范围并说明必要性。
- 每轮写共享 LOG 与自己的结构化 NOTES。W/H 在落笔时按当前最大号加一，并检查重复；LOG 和 agents README 仅追加，不改写他人历史。用户要求的指挥卡仅在对话中给出，且不用表格。
- 三项结构自检：耦合方向、状态/资源所有权、重复规则/序列化。最终验收另核对局部维护、接口兼容与迁移。

## 文件清理

先辨认用途与引用，再清理具体文件。保留源码、锁文件、fixtures、资源来源、有效设计与审查记录；历史材料用清楚的“快照”标记与入口隔离。`target/test-tmp` 及前端测试数据可能含真实实例；不因被 Git 忽略就递归删除。构建缓存优先保留以减少重复编译。
