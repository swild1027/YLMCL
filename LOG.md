# 审查日志（索引，非详述）

## 第 14 轮 · 镜像/冷却/重试轮/panic 终止行

审查人：ds-reviewer
审查对象文件：crates/ylmcl-download/src/{mirror.rs,health.rs,manager.rs}、crates/ylmcl-orchestrator/src/lib.rs、crates/ylmcl-cli/src/{main.rs,lib.rs,config.rs}、crates/*/tests/（迁移前提交 979e5ff，本仓库导入为 406160a）
发现：六点全落地（198 passed / 0 failed / 1 ignored；真机 auto 52s exit 0）。P1-1 只熔断跳过、无记分重排（旧版 Downloader.cs:271-297、321-322 有 HostPenalty）→ bmclapi 档 240s 未完成、8 次冷却；P1-2 冷却计入熔断（可能误判整轮）；P1-3 重试轮与冷却互拆；P2-4 YLMCL_TRACE_SOURCES 生产钩子；P2-5 冷却日志按文件刷屏；P2-6 README 口径
下一步：第 15 轮指挥卡（记分重排 + 冷却不计熔断 + 重试轮避让冷却 + 三个 P2 收口）

## 第 15 轮 · 全仓架构与代码审查 · 2026-10-29

审查人：gpt-reviewer
审查对象文件：Cargo.{toml,lock}、crates/（5 crate / 44 Rust 文件，含测试）、fixtures/、README.md、docs/ENGINEERING.md、LOG.md
发现：7 P1 / 11 P2 / 1 P3；重点：恢复误删、联接越界、natives 事务外写入、硬链接污染、共享缓存竞态、冷却熔断、元数据旁路；另含取消/任务隔离、JVM 参数、计量、终止行与干净检出失败。当前目录 201 passed / 1 ignored，fmt/clippy 通过；干净导出 golden 1 项失败。详情索引：[审查报告](docs/REVIEW-2026-10-29.md)（F01–F19）。

## 2026-10-29 12:21 · Rust 项目独立化与 README 索引

时间：2026-10-29 12:21
执行者：ds-executor
修改：新建 ylmcl-rust 独立项目（5 crate / 44 个 .rs / 13 个 fixtures）；README.md 补 P0 与第 9–14 轮进程、架构、逐文件目录、测试地图；原 rust/README.md 移入 docs/ENGINEERING.md；纳入 docs/REVIEW-2026-10-29.md；补 fixtures/home/cache/.gitkeep、fixtures/temp/.gitkeep；旧 ylmcl_work/rust 只留迁移指针；提交 406160a、9ce382d、dffc108。
结论：201 passed / 0 failed / 1 ignored；fmt、clippy 通过；git archive 干净导出 launch_plan 2 passed；两仓库工作区干净。
遗留：target/ 未迁移；旧主文档称 6 条 golden，新索引按 launch-plans.json 记 5 个场景，待核口径。
下一步：P1-1 Tauri v2 壳 + tauri::ipc::Channel + data-rust；干净网络补 128/64 各 3 次中位数。
