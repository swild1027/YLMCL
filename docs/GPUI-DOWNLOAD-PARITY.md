# 下载中心：前端分支、接口和验收口径

用户反馈的断点是「点击左栏下载中心后只有安装表单」。恢复的是**浏览目录 → 确定版本 → 明确目标与材料 → 提交/取消 → 任务和收据 → 返回浏览**，不是给原表单加菜单。玩家和服主下载范围不同；本页为玩家链路，服主的建服及扩展见[总对照](GPUI-PARITY.md)。

## 点到哪一层，就追到哪一个所有者

| 从正常入口实际走的分支 | 旧界面、命令与传递的事实 | 原生落点 / 本轮证据边界 |
| --- | --- | --- |
| 左栏「下载中心」→ 原版、模组、整合包、光影包、材质包、数据包、下载任务 | `DownloadCenter.tsx` 与 `downloadCenter.ts`。分类、图标、高亮、保留查询与滚动属于界面，不触发安装。 | `download_center.rs` 绘制原有物品图标；下载面板和工作区标题栏分开。新旧真窗操作分类跳转、任务返回。 |
| 原版 → 最新两项、搜索、正式/快照/特殊/历史/其他 → 展开/更多 → 具体版本 → 返回 | `NativeGameCatalog.tsx` → `list_game_catalog` → `AppService::game_catalog(GameCatalogRequest)`；类型与日期来自清单，特殊只是分类，不能凭列表硬添版本。 | 原生以同一个清单分组。共享 `catalogFacts.json`，精确版本选择不由前缀猜；目录返回保留搜索、展开和位置。已实操搜索打开/回到原处；尚需逐输入法、极端滚动/焦点验。 |
| 具体版本 → Fabric / Forge / NeoForge → 选发行版 / 不添加 / 清除 / 重试 → 安装方案 | `query_component_catalog` → `component_catalog` 每种加载器独立，确切 `game_version`、`component_ids`；按来源事实展示，失败不当作“无版本”，失效选择不能提交。 | 原生按 lane 更新；组件选择和安装面板分栏。展开、精确版本与只创建可测；各 Forge/NeoForge 安装器、失效版本恢复不由这一条采样外推。 |
| 安装方案 → 高级 → 选择已知 Java / 浏览 → 创建并安装 / 重开后继续 | `list_java`/系统选文件 → `create_and_install(CreateAndInstallRequest)`；`installer_java` 只进入任务，不写 `instance.java`，有持久幂等键。 | 原生保留可恢复确认，比较后原子写、确认回执后清理，不关掉未完成任务。草稿独立测试过成功读回、旧窗口不能覆盖和坏文件不覆写；真实运行时使用哪个 Java 必须另验。 |
| 手动创建 → 精确值/目录建议、组件版本、离线名、游戏 Java → 提交后进实例库，或取消 | `NativeCreateDialog.tsx` → `create_instance` → 明确 `select_instance`；可无目录手输，不把用户指定的游戏 Java 送进安装器。 | 原生实际创建隔离实例并读回持久选择；不用样例版本掩盖空/错误。 |
| 社区分类 → 来源 → 中文/英文、Minecraft 版本 / 加载器、分道/更多、想试试、来源配置 | `NativeResourceSearch` / `ResourceResults` → `search_resources(ResourceQuery)`、`resource_bookmarks`、`set_resource_bookmark`；分类、版本/适用加载器、来源及分页独立。 | 原生读两来源，版本在项目列表前；模组还可选加载器，能用已知实例预填，也可清除/修改。目录条件直接进两条来源请求，“本地 Mod → 查找适配 Mod”带原实例从入口预填，进入项目沿用，不把 1.21.1 默换成较新的游戏版本。项目标题、封面和事实分层。五类实际进入列表、收藏入口等；目录结果是同一原生虚拟滚动面，表头和尾部也是其中的项目；页内换条件会取消过期的只读请求。新增的性能路径不代替对触底分页、短长筛选与焦点的实操。缩略图仅从受限 HTTPS CDN 获取，不参与安装判定。 |
| 项目 → 原出处/百科 → 游戏版本 / 加载器 → 具体发行文件 → 查看事实、依赖、受限状态 → 确认/取消 | `ResourceDetail` / `ResourceDownloadDialog` → `list_resource_files(ResourceFilesRequest)`，`source`、`project_id`、`game_version`、`loader`、`page`；Modrinth 数据包使用 `datapack` 加载器标签，复验文件时仍以来源为准。 | 两壳真实浏览五类至确认。项目链接只打开限定的公开站点；不会把封面或链接当作可安装文件。文件页面不能代替具体文件、来源受限不能伪装成功。 |
| 确认 → 兼容实例 → 数据包再选世界，其他资源与整合包分别提单 → 看实际回执 | `list_resource_worlds` → `start_download(DownloadRecipe::Resource/OnlinePack)` → `wait_download`。目标区分 `Mods`、`ShaderPacks`、`ResourcePacks`、`DataPacks { instance_id, world_id }`；整合包新建实例。读取已保存的文件命名偏好和 SHA-1（有则提交）。 | 原生不把适配判断当写入授权；精确回执关联实例、来源、项目和文件。真窗数据包验证只写第二世界；未对五类下载/运行全组合签字。 |
| 已安装资源 → 目标实例 → 核对文件 / 启停 / 取消移除 / 确认移除 | `list_installed_resources`、`check_resource_file`、`set_resource_enabled`、`remove_resource_file`；凭 `instance_id` 与 `receipt_id`，不是按文件名删除。 | 原生真窗已走通同一数据包的收据循环。 |
| 整合包 → 导入本地 → 选择 ZIP / 估算 / 保留修复材料 / 安装 | `import`、`estimate_pack_download` 等由已有导入面板负责；不是“在线整合包”分支。 | 复用原生导入流程。这一轮已操作入口与取消；早期坏包重试证据不替代各格式实际安装。 |
| 下载任务 → 从链接下载 → 目录 / 可选校验 → 完成 → 保留/移除记录 | `DownloadLinkDialog` → `choose_download_directory`/系统选择器 → `start_download(UrlDownloadRequest)`，`UrlDownloadResult.verification` 区分本地指纹和来源校验。 | 回环真窗用指定 SHA-1 核对下载结果；移除的是任务记录，文件 SHA-1 不变。平台链接失效、需授权的实机分支另验。 |
| 任务详情 → 进度/失败文件/技术日志/此前执行 → 暂停/继续/取消/重试 → 实例、诊断或原资源 | `NativeConnection`/ `TaskResultActions` → `active_downloads`、`download_history`、`status_download`、`control_download`、`retry_download`、`dismiss_download`、`subscribe_job`、`download_origin_activity`。可操作性来自任务快照；技术日志是有界采样。 | 原生详情对同一代执行操作，动态订阅不代替持久事实；从任务启动仍走同一启动链。取消/中断/恢复及复合任务 UI、进游戏未在本轮按全部类型实操。 |

## 如何重查

- `node scripts/gpui/protocol-inventory.mjs <新文件绝对路径>` 列出旧 Tauri 注册命令、实现声明、旧端字面消费者及套件操作调用位置。**字面命中不是覆盖率**：动态转发和闭包要追到所有者；没有字面消费者也不能直接删命令。
- `node scripts/gpui/reference-download.mjs <旧 EXE> <隔离测试目录>`。逐项点击旧真窗，分别输出分支日志和不含参数值的 IPC 命令/字段。禁止把枚举次数当成实操。
- 原生使用 `scripts/gpui/verify-download-center.ps1`（`-LiveFile` 才写临时世界）、`verify-download-link.ps1`（只写回环夹具）、`verify-catalog.ps1`；不访问日常资料，也不代表已进入游戏。
