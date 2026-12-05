# 当前交接

## 主仓

主仓 `dev/main`、分支 `main`。产品 Java 选源 `b4afb3e74cdeaec3bd5d7daa8dc4688319d1e381`，干净构建所需的深扫代码位置修复 `fd767ce1d35b4a466cbe66d3c6b6e70f91bbf4d8`。Windows x64：Temurin 在 GitHub、清华、中科大和南阳理工之间按 ZIP 短样本排序，自动补装另以 Azul Zulu 同大版本正式版参与；手动选定发行版不换厂商。共享下载/续传与校验，原有兼容本机 Java 优先。服主建服准备 Java、玩家和加载器安装共用自动入口；未跑真实完整建服或进入 Minecraft 世界。详细边界见 [F120](FAILURES.md#f120--java-的单源慢路与厂商-api-的近似大小)。

**验收。** 独立树 `../trees/java-source-verification`，分支 `codex/java-source-verification`，HEAD `83a04a32dc236170f735b7f1de64503e71dffc78`，与产品 `fd767ce` 文件内容相同，干净。32 项 Java 回归、17 项扫描回归、启动规划和 20 次真实测试 JVM、版本库 Edge 回归、公网 Java 8 自动选源至安装约 12 秒并执行 `java -version`、独立执行经官方 SHA-256 校验的 Zulu Java 8。3 个国内镜像完整 ZIP 均符合 Temurin 官方 SHA-256。证据统一在 `lab/diagnostics/runs/20261204-java-sources/`。

**交付。** 优化桌面制品在 `lab/history/java-source-20261204/Java 智能选源版/`，独立资料快捷方式不写用户现有资料。旧 Java 任务和存档未改；其他未提交文件、现有候选及未提交并行候选说明都保留。未推送或发行。深扫及统一诊断的前一轮证据和制品仍见 `git show ababba1:agents/CURRENT.md`。

## 本机验收与历史

- 本机开发总目录为 `<workspace>`，当前主仓是 `dev\main`。日常只使用这一棵工作树。有并行任务才在主仓之外新建关联树，结束后留 Git 引用、独有成果和必要证据。
- 当前体验在总目录的 `lab\experiences`；朋友提供的私有配置只作回归输入，独立于可重建的源码。服务端样本、存档和签名材料均不进 Git。开发者无需持有这些私有材料也能执行常规检查。
- 上一份完整状态和各候选 SHA：`git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:agents/CURRENT.md`。旧报告的本机路径保留当时含义，迁移映射由本机总目录的索引说明。
- 当前产品的边界仍见[路线](../docs/ROADMAP.md)、[世界回退点](../docs/WORLD-POINTS.md)与[失败案例](FAILURES.md)。历史材料只存 Git，不复制到当前主工作树，见[历史索引](../docs/archive/README.md)。

整理验收：从工程整理提交 2ed70b1 的独立浅克隆执行仓库检查、锁定依赖安装、工作区 Rust 检查、原生前端与 Windows 桌面壳构建、前端单测及浏览器回归。历史归档可选校验覆盖 90 项来源、87 份去重原件；常规构建不读取历史提交。服主配置样本、两份回退点记录及玩家体验窗口在新路径另验。

## 工具链

- 主仓 `dev/main` / `main`，对照基线 `24807f0` 及当时已有的未提交代码；未建候选树。本次只改工程规范和工具交接，其他未提交输入保留。已安装并用 Cargo metadata 实测 `jq 1.8.2`；它不是构建或 CI 依赖。`cargo-deny` 未安装或接入，前端单测和浏览器／原生验收入口不变。
- Windows 热缓存对照覆盖 `ylmcl-core` 和 `ylmcl-server-suite` 的非 doctest 目标。两种运行器发现相同的 104 条用例（含 1 条忽略），均通过 103 条。整条命令耗时：串行 `cargo test` 4.96 / 5.25 秒，4 路 `nextest`（零重试）4.83 / 5.00 秒；没有显示值得切换默认入口的收益。证据在 `lab/diagnostics/runs/20261205-121604-nextest-trial/`。如继续评估，优先测完整 Rust 工作区和独立 Tauri、核对 doctest 及并发冲突；本次不代表整套 CI、原生窗口或真实游戏／开服验收。
