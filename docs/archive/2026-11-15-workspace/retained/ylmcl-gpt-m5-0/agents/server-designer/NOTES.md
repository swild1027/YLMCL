# server-designer NOTES

第 17 轮：只读产出 `docs/SERVER-SUITE.md`（240 行，12 项决定/理由/未决项 + 复用清单 + 不做什么 + 3 个拍板项）。
未改代码/README/ROADMAP；未建 crate。

关键判断：
- 服务端不复用客户端 `InstallPlan`（客户端形状，见 install_plan.rs:205-219/1421-1436）。
- 停服备份闭环用独立 `backup.lock` + staging 目录 + JSON 事务索引；不复用安装事务提交日志。
- 在线备份只覆盖世界区域文件，插件/外部 DB 明确排除。
- SHA-256 缺口：storage/download 目前只认 sha1；ring 已在 lock 依赖图（Cargo.lock:872-883）但需拍板直接依赖。
- 验签：现有 update.json 只做形状校验（cli/update.rs:137-143），扩展通道必须 Ed25519 真实验签。

待拍板：ring vs sha2；关闭 UI 后的默认后台行为与管理进程形态；签名密钥托管与 canonical manifest 规范。
