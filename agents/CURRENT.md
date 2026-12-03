# 当前交接

## 主仓

当前产品 `5b42104c2a32021691199cd399bc4330c1acd31f`（`main`）；独立验证树 `../trees/pack-format-verification` / `codex/pack-format-verification` 同一 SHA。主仓原有 33 个已跟踪修改和 2 个未跟踪 VersionArtwork 文件保留在提交外。本机验收宿主含这些既有工作区修改；干净提交另跑启动矩阵、封面和本地实例测试。未推送、未作产品 Release。

**本轮修复。** 通用识别 Win64 原生库的标准 classifier 和扁平 artifact 坐标，保留原版/加载器已有的提取规则。版本库按本地包格式、目录布局和标题菜单配置识别封面，个人自选图和原包图优先。详见[已证实反例 F102、F103](FAILURES.md)。启动兼容性优先于性能；[十格式真 JVM 检查和版本规划对照](../docs/DEVELOPMENT.md#启动兼容回归)已接入 CI。本轮只运行了本地等价检查，未触发托管 CI。

**验收。** 三个实际包均在隔离副本验证：GTNH 2.8.4 / MC 1.7.10 / Java 25、GregTech Leisure 和剑与王国 / MC 1.20.1 / Java 17；另验原版 26.3、Fabric 26.2、NeoForge 1.21.1 纯加载器。六个进程均正常关闭，详情、截图和是否到主菜单见本机总目录 `lab/history/desktop/pack-compatibility-5b42104/验收报告.md`。三份实际美术均在当前 WebView2 版本库内成功解码。未进入或操作用户世界；NeoForge 对照不代表整个 ATM10 包。服主端不使用客户端标题菜单和 LWJGL 游戏窗口；原签名 QA 套件与当前宿主另走双端真窗检查。

**工件和历史。** `dev/build/pack-compatibility/2b363207d6eb96d956e52385aad4721eca257306550f2127ca56d4eb2c273c0a/` 是修复版。先正常关闭旧窗口，新、旧两个已提供的验收入口均复用原 QA 资料和 WebView 目录；未覆盖用户游戏目录或原发行 exe。上轮[双端升级](../docs/SHARED-UPGRADE-PLAN.md)产品 `d3d3d3f`，交接 `8ce842b`；既有验证树 `dual-upgrade-verification` 和 PGO 基线树 `dual-pgo-baseline` 分别在 `d3d3d3f` 和 `bf186ae`，无在途修改。

## 本机验收与历史

- 本机开发总目录为 `<workspace>`，当前主仓是 `dev\main`。日常只使用这一棵工作树。有并行任务才在主仓之外新建关联树，结束后留 Git 引用、独有成果和必要证据。
- 当前体验在总目录的 `lab\experiences`；朋友提供的私有配置只作回归输入，独立于可重建的源码。服务端样本、存档和签名材料均不进 Git。开发者无需持有这些私有材料也能执行常规检查。
- 上一份完整状态和各候选 SHA：`git show 9b73dc7d14bb800d039a12c5e8aa52ac9234b32a:agents/CURRENT.md`。旧报告的本机路径保留当时含义，迁移映射由本机总目录的索引说明。
- 当前产品的边界仍见[路线](../docs/ROADMAP.md)、[世界回退点](../docs/WORLD-POINTS.md)与[失败案例](FAILURES.md)。历史材料只存 Git，不复制到当前主工作树，见[历史索引](../docs/archive/README.md)。

整理验收：从工程整理提交 2ed70b1 的独立浅克隆执行仓库检查、锁定依赖安装、工作区 Rust 检查、原生前端与 Windows 桌面壳构建、前端单测及浏览器回归。历史归档可选校验覆盖 90 项来源、87 份去重原件；常规构建不读取历史提交。服主配置样本、两份回退点记录及玩家体验窗口在新路径另验。
