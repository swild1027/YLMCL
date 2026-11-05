# 历史资料归档

这里保存有追溯价值的阶段性报告，不作为当前功能、缺陷或发布状态的依据。当前计划、架构、接口和运行入口统一放在 `docs/` 根目录；接手时先读根 `AGENTS.md`，不要从归档重建当前任务。

- `ACCEPTANCE-*`、`REVIEW-*`、`CODE-REVIEW-*`、`CONTRACT-REVIEW-*`、`ARCHITECTURE-AUDIT-*`：对应日期的验收与审查快照。
- `M1-INTEGRATION-*`、`SUPPORT-EVIDENCE-*`、`ENGINEERING-R20-SNAPSHOT.md`：M1 与早期工程的证据和目录快照。
- `FRONTEND-MOCK.md`：已结束的 mock/preview 设计记录，不代表当前真实桌面业务。
- `frontend/`：M1 至 W5 的前端设计、交接和验收报告；同一目录同时保存原 `frontend/M1-*` 与 `frontend/docs/*` 的来源文件。
- `quality-reports/`：原自动审查与进度巡视输出，包括 rounds、问题清单和总指挥报告；仅作历史参考。

`agents/LOG.md`、`agents/README.md` 和各身份 `NOTES.md` 按协作协议只追加，不搬入此目录，也不修改旧条目中的代号、路径或提交号。旧报告中的路径、行号和 SHA 应对照其原始提交；改写后的提交正文保留 `X-Original-Commit` 与 `X-Original-Subject` 供追溯。

本地产物不进 Git。`target/`、WebView、测试截图和前端测试数据可能包含真实实例或运行证据，不能因目录已忽略就递归删除。
