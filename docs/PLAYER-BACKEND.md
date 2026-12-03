# 玩家工作台：后端与前端接线

入口为 Rust `AppService::player_tool`。桌面宿主使用 `invoke("player_tool", { request })`，CLI 使用 `ylmcl-cli player --data-dir <资料目录> --request <UTF-8 JSON 文件>`。成功返回 `{"kind":"…","value":…}`（纯完成为 `{"kind":"done"}`）；失败沿用 CommandError。具体字段、可空值与枚举在[唯一 wire 定义](../crates/ylmcl-contract/src/player.rs)。本轮没有新增 React 页面，也没有延迟游戏文件到运行期间下载。

## 分发与报价

| 操作 | 含义 |
| --- | --- |
| `index_donor / list_donors / forget_donor` | 显式选择只读游戏根。索引 assets 对象、索引与日志配置，libraries、版本与 Mod/资源包/光影的归档；不扫整盘，不跟随目录链接。重新登记即重新索引。移除登记不删除任何游戏文件。 |
| `make_map / remember_map` | 从发行文件生成地图；登记整文件 SHA-1、长度和有序块摘要。普通内容按滚动边界分块；ZIP/JAR 可携带局部文件头的 DOS 时间字段和归一化摘要，使仅重建时间不同的压缩记录仍能复用。地图不含正文、可执行命令、URL、文件名或目标路径；实现见[材料库](../crates/ylmcl-download/src/materials.rs)。 |
| `game_cost / install_cost` | 注册前按版本、组件和准备安装的目录估算，或为具体实例估算。使用真实版本图与资源索引；按摘要去重。读取和校验已经安装/缓存的文件，单列索引估计可借用量、预计还需传的已知字节、未知大小与未解析项。不会运行加载器处理器或发布实例。 |
| `pack_cost / platform_pack_cost` | 解析本机 mrpack 或 CurseForge 客户端 ZIP，或按已选平台项目/发行文件取得可校验的包清单。在线预览与安装共用受锁的容器；不安装成员。只计算该包成员，游戏本体、Java、加载器不混入结果。其他本地导入格式不能冒称已有精确报价。 |
| `resource_cost` | 从来源解析选中的发行文件，按当前实例核对版本、加载器声明及已启用且摘要匹配的来源收据。返回直接声明依赖状态；不能把无收据、未声明的版本约束或未知依赖体积当作已验证的缺件或零字节。 |

例：`{"op":"game_cost","version":"1.20.1","game_dir":"A:/Games/new"}`。登记地图后无需打开新下载入口；正常安装/资源下载在固定可信 SHA-1 的路径上先尝试本地材料，再合并相邻缺段向原来源请求 Range。来源忽略 Range、旧材料变化、拼装结果不匹配、可复用块不足或缺口过于零碎时走完整下载。只发布整文件摘要及长度通过的独立文件。快照报价不锁死可移动磁盘；索引可用不等于执行时一定命中。

Forge/NeoForge 有安装器阶段时，已知可独立获取的资源可以进入缓存，与加载器加工重叠。共享来源/全局预算，预取移交给正式传输，同一项不重新分配尝试次数；失败或取消会收尾。游戏根仍只有原有事务提交点。网络限速、磁盘争用和已经完全命中的缓存不会因此必然变快。

## 联机与故障实验

- 玩家对单和 Mod 管理共用 JAR 枚举与描述读取。对单按需读取启用文件的现有字节，导出 v2：有身份的文件保留模组声明，无可靠身份的文件仍保留独立指纹记录。仅含可分享文件名，不带路径。比较时先按摘要和份数，再对剩余条目按唯一 ID 或文件名解释差异。旧 v1 清单可读，但不能补出过去省略的指纹；文件一致不等于配置、存档、服务器握手一致。
- `compare_for_server` 接受玩家预览的两份对单 JSON 文本和可选的服主必需项列表（没有声明传 `[]`）。每一条声明返回 mod_id、版本/摘要条件及 `satisfied / change_required / unknown`。朋友多装一个文件不是服务器要求；次级 Mod 身份也不继承外层 JAR 的版本。结果不是实际联机握手成功证明。
- `suggest_trials` 按实例和**指定启动尝试**读取其会话日志尾部，在明确的错误行寻找本机已启用 Mod 的标识，返回行号与可操作的 row_id，不导出日志、路径或凭据。出现名字只是候选，不是定责；尚未创建游戏进程和没有可用信号分别报告。
- `create_trial` 的 `spec` 包含 request_id、instance_id、可选候选环境 environment_id、可选 world 及一个 change。相同编号和条件复用原副本，条件改变则报错。可以更换/启停一个 Mod，或只改变 Java、内存、GC；替换 JAR 要求明确选择文件及 SHA-1。已知受管前置的停用受依赖检查。对两个完整环境的比较不能归因到单个 Mod。
- 准备时复制选中版本的运行材料、常用整合包目录、指定世界；非标准顶层输入可在 `extra_inputs` 逐个列出。写入独立目录，支持时使用写时复制，不使用可写硬链接。不自动继承账号、自动进服或执行外部启动脚本。副本隔离的是文件与实例状态，**不是不受信任 Mod 的操作系统沙箱**。
- `run_trial` 接收 trial_id 与观察期限 timeout_ms。**每次运行从模板另备一个可写实例**，run_instance_id、attempt_id 与 session_id 可定位这一次；首次启动生成的配置和保存的世界不会污染下一轮。观察期结束不代表失败，也不会因此停止 JVM。`list_trials / trial_runs / trial_report` 用于重开后找回记录、观察原会话与比较。至少两组各两次、运行输入未漂移、基线同一非零退出码、候选正常退出，才报告该退出差异；启动前失败、进入世界和唯一病因均不可由此推出。

## 性能、验收卡与环境撤销

`capture_metric` 绑定 trial_id、真实启动编号 run、场景 scenario、冷暖标记 warm 与指标。启动至进程报告耗时取自该次启动；PresentMon CSV 可读 MsBetweenPresents，按 ProcessID 匹配。还支持带明确毫秒列的 frame_time_ms / client_tick_ms / server_tick_ms。客户端或服务端 tick 可以直接读取**该次运行副本**的原版 F3+L ZIP（所选端 metrics/ticking.csv、@tick、ticktime 纳秒，换算为毫秒）；省略 csv 且只有一个采样包时自动定位。没有帧捕获时不编造 FPS，客户端 tick 不等于帧时间。玩家负责实际进入指定观察点、预热、制备采样；后端不在平常游戏中常驻探针。`compare_metrics` 比较同场景、同冷暖、同指标和同采样口径；提供各轮分布与样本量，多轮才汇总差值，不把重复导入当独立样本。

`save_card / list_cards` 为指定实例的一个世界留验收项：

```json
{"op":"save_card","id":"factory","instance_id":"实例编号","world":"旧世界","title":"升级前的工厂","checks":[
  {"kind":"container","point":{"dimension":"minecraft:overworld","x":1,"y":120,"z":1}},
  {"kind":"manual","point":{"dimension":"minecraft:overworld","x":3,"y":120,"z":1},"description":"传送带确实在送料"}
]}
```

`check_world` 接收 instance_id、card_id 和 trial_id，比较与原卡同源的停止副本；要检查**实际玩过的那次**，传 run_instance_id。支持可识别的 Java Anvil 内置/自定义维度、现代 block_entities 与旧 Level.TileEntities、gzip/zlib/未压缩和外部区块文件。机器项只核对容器类型、物品标识与总数，不判断物品附魔、模组自定义仓储或机器运转。没有可读数据、压缩形式不受支持或待生成战利品都不能判通过。`review_world` 只记录人工项的观察，副本内容改变后旧确认失效。

`begin_environment_edit / seal_environment_edit / undo_environment_edit / list_environment_edits` 以实例和编辑编号绑定一次操作。先 begin，通过正常所有者修改，再 seal，撤销先以 apply=false 预览。支持运行设置、Iris/OptiFine 的光影选择配置以及指定 Mod 的启停（target 为 `{"mod_enabled":{"row_id":"…"}}`）。恢复仅触及所选环境对象，运行参数按实际变动字段恢复；遇到后续不同改写拒绝覆盖。Mod 启停沿原有资源/收据逻辑；若涉及 Mod 的改动后世界已经变化，返回 trial_required，让玩家在副本试验，不回滚存档。不是任意安装器、整包升级或任意目录的通用撤销。

## 时刻与服主工作台

`pin_moment / list_moments / moment_image` 将便签和可选 PNG 绑定到稳定实例 ID。图片按实际解码、大小和像素数检查，留存在玩家记录而非可回收下载缓存；源截图被移动或删除不丢记录。重命名保持身份，并排安装/新登记的不同实例不自动共享记忆。

服主进程沿原管理 RPC 增加 `saveServerRequirements / serverRequirements`（明确的服主声明，不猜握手），以及 `saveWorldCard / worldCards / checkWorldCard`。保存卡以已发布 backupId、服、世界目录、checks、title、requestId 为依据；检查时目标 id 必须是从该服、该份备份创建的**已停试恢复副本**，cardId 为原保存请求编号。两端共用[只读区域解析器](../crates/ylmcl-core/src/world.rs)。原服可以继续服务；测试副本文件、历史备份和客户端世界各归各的所有者。
