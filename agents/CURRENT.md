# 当前交接

## 主仓

主工作树 `main`，产品提交 `efdcd0ba1ec924c74777d5af8b22ad2bdca7e827`。无候选树、推送或产品发布。原有 33 个已跟踪文件的修改和 2 个未跟踪文件均保留，未带入构建或提交。

服主资源目录与发行文件复用客户端连续预取、追加、去重与单批重试。主体使用各自的滚动容器、平台接口与安装规则。关键词搜索保留外框唯一焦点态；筛选重置数据不收缩当前可见区域，从详情返回到原卡片与原位置。新建服切核心保留标签与页面，只替换标签下方的表单。见[工作台](../docs/SERVER-WORKSPACE.md)与[反例 F95](FAILURES.md#f95--筛选时没有调用-scrollto页面仍会跳到顶部)。

已验：受控 Edge 覆盖等待与短结果、47 个唯一项目与 18 个发行文件、重试和原卡片焦点；Windows 签名真窗实际浏览 Modrinth，Paper → Spigot 保持 140px，12 → 24 项后进入项目并返回原卡。127 项前端单测和 13 个浏览器流程、相关构建与仓库检查通过。朋友配置回归 `run-dwhWSu` 通过，未运行真实服。原来两个快捷方式对应的体验宿主、服主 ZIP 和已安装模块均已更新；未改用户服务器清单或既有插件文件。证据与边界：`archive/verification/server/catalog-flow-efdcd0b/验收.md`。无在途修改。

上一轮建服任务主改动 `399a87a`，选择器修正 `6549600`，验收 `archive/verification/server/creation-tasks-399a87a`。服主插件下载控制与管理见 `archive/verification/server/extension-control-b6f48b3`，侧栏人物窗外跟随见 `archive/verification/player/pointer-handoff-b2f0c6f`。

## 本机验收与历史

- 本机开发总目录为 `<workspace>`，当前主仓是 `dev\main`。日常只使用这一棵工作树。有并行任务才在主仓之外新建关联树，结束后留 Git 引用、独有成果和必要证据。
- 当前体验在总目录的 `lab\experiences`；朋友提供的私有配置只作回归输入，独立于可重建的源码。服务端样本、存档和签名材料均不进 Git。开发者无需持有这些私有材料也能执行常规检查。
- 上一份完整状态和各候选 SHA：`git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:agents/CURRENT.md`。旧报告的本机路径保留当时含义，迁移映射由本机总目录的索引说明。
- 当前产品的边界仍见[路线](../docs/ROADMAP.md)、[世界回退点](../docs/WORLD-POINTS.md)与[失败案例](FAILURES.md)。历史材料只存 Git，不复制到当前主工作树，见[历史索引](../docs/archive/README.md)。

整理验收：从工程整理提交 2ed70b1 的独立浅克隆执行仓库检查、锁定依赖安装、工作区 Rust 检查、原生前端与 Windows 桌面壳构建、前端单测及浏览器回归。历史归档可选校验覆盖 90 项来源、87 份去重原件；常规构建不读取历史提交。服主配置样本、两份回退点记录及玩家体验窗口在新路径另验。
