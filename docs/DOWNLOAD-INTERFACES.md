# 下载包前置架构与接口决策

2026-11-06，leader定稿。用户要求主控在实施前把控架构、接口与计划并在工作区讲清楚；提速不等于转移这项责任。本文是DOWNLOAD-PACK的设计约束及待实现M0变更，不是第二套DTO或已实现声明。序列化仍以Rust contract为权威；当前代码输入8b13d1ad，状态/owner/依赖见[ROADMAP §9](ROADMAP.md#9-当前调度与交付接点)。

## 1. 调用链与唯一owner

React页面→frontend单一acquisition/catalog Gateway→Tauri薄命令→AppService→既有来源/规则/下载/存储。CLI→同一AppService。目录、兼容/安装判据、幂等、收据/任务终态由后端决定；前端仅保存选择草稿与显示，不从文件名、来源字符串或note另算支持。

- ds-executor一次定义contract与app业务签名/字段/错误/样本，维护CLI和INTERFACES，不写React/Tauri。
- gpt-executor消费同一版本的wire及fixture，维护TS镜像、集中映射、Tauri参数/命令注册，不改变业务含义。
- ds-reviewer按下面消费矩阵组装精确SHA并检查，两端各自绿灯不等于组合绿灯；问题回原owner。
- leader在实施前规定职责、语义、兼容方向与变更接点；遇关键分歧及时裁定，正常接线无需逐条审批。发现本文决策无法被现有结构满足，先提具体反例，不自行另造协议绕过。

## 2. 当前目录接点（以738fc27/c541132为实现起点）

- `list_game_catalog`：Tauri invoke参数固定包裹为`{ request: GameCatalogRequest }`，转`AppService::game_catalog(request)`，返回`GameCatalogSnapshot`。
- `query_component_catalog`：同样以`{ request: ComponentCatalogRequest }`包裹，转`AppService::component_catalog(request)`，返回`CatalogSnapshot`。
- 命令名以contract已有CATALOG_GAME_COMMAND/CATALOG_COMPONENT_COMMAND常量为准；壳注册、TS调用和测试要一起核对，不能各造别名。既有实例命令参数格式不因这两项改动而迁移。
- 游戏请求：可选channel/limit；类别release/snapshot/historical/unknown。来源时间/排序、channel与limit投影统一由app完成，CLI/React不各实现一套筛选规则。若现代码仅在CLI投影，应在M0补齐服务侧一致性；源清单失效是错误，请求筛选后的合法空集不伪装成网络失败，验证规则应区分两者。
- 组件请求：精确game_version及可选component_ids，空过滤表示查来源能发现的组件。返回game_version/source_id/as_of/categories/components及加法failures/empty_reason；每条组件都绑定本次游戏版本。前端换版本时清除失效选择并用请求代次阻止迟到结果覆盖新版本。
- 路由shader/resourcepack/datapack分别映射wire shader_pack/resource_pack/data_pack，集中一次转换；tasks是视图，不是资源类别。

### Fabric映射坐标与游戏身份

2026-11-06来源语义裁定：`intermediary.version`是映射坐标，不能作为所有游戏版本的身份。Fabric Meta在非混淆且没有专用映射时使用`net.fabricmc:intermediary:0.0.0`空映射；官方profile的`inheritsFrom`仍是实际游戏id，且不加入intermediary库。依据为官方提交`14c83c077b6d9a81c494fb559833f93ce108a5b4`的[常量](https://github.com/FabricMC/fabric-meta/blob/14c83c077b6d9a81c494fb559833f93ce108a5b4/src/main/java/net/fabricmc/meta/utils/Reference.java#L38)、[来源分支](https://github.com/FabricMC/fabric-meta/blob/14c83c077b6d9a81c494fb559833f93ce108a5b4/src/main/java/net/fabricmc/meta/data/VersionDatabase.java#L110-L123)与[安装profile](https://github.com/FabricMC/fabric-meta/blob/14c83c077b6d9a81c494fb559833f93ce108a5b4/src/main/java/net/fabricmc/meta/web/ProfileHandler.java#L102-L118)。

- ds-executor在既有Fabric来源及安装adapter内修正，游戏身份、映射坐标分离；请求/缓存/结果绑定精确游戏id，实际选定profile的`inheritsFrom`与loader坐标校验不得省略。不在React增加`26.x`/`0.0.0`特判，不把此规则扩到其他来源，不新增通用注册中心。
- no-op只按已识别的Fabric来源语义处理；旧混淆版本真实映射错配、异常坐标、错误profile仍拒绝，不能仅凭HTTP 200或任意`0.0.0`放行。覆盖旧版正常/错配、非混淆no-op与错配profile；同时检查目录和安装路径，避免只修列表。
- 官方[列表实现](https://github.com/FabricMC/fabric-meta/blob/14c83c077b6d9a81c494fb559833f93ce108a5b4/src/main/java/net/fabricmc/meta/web/EndpointsV2.java#L98-L110)会枚举loader集合；条目出现不证明该组合可启动。沿下节区分发现、安装通路和全流程验证，质量按后端修复SHA与前端消费SHA复核。

## 3. M0必须统一的支持语义

现有`availability=supported`保持原契约含义：该版本/组合的全流程有证据。**发现发行+存在adapter不足以返回该值**；不得只改注释让两端自行理解。

本轮最小加法设计：在ComponentCatalogEntry新增Rust `Option<bool>`、wire可选布尔字段`installable`（缺省未知，None序列化省略），单独表达当前安装通路能否尝试；旧字段/旧枚举字符串不改。后端落实Rust定义/注释/fixture及集中判据，前端同步镜像/守卫/显示。该字段现在尚未实现，不能先假定服务已返回。

- supported表示已验证支持；若没有完整证据但已取得版本且有真实安装通路，availability保守为compatibility_unknown、installable=true，UI显示可尝试但未验证，不显示已全面支持。
- 没有发行、未适配、来源受限、组合冲突均不可尝试；这些状态与installable=true并存为矛盾输入，应拒绝/保守禁用，不让前端猜哪一个优先。
- 新响应缺省installable时，只有旧supported可沿旧判据；unknown不自动变可安装。修改组件/版本或实际提交前后端仍须重求约束，目录可选不是提交授权。
- 所有目录可安装筛选/组件选择共用该业务判据，不能只补UI标签而留下CatalogSnapshot旧过滤路径。来源ID及组件类型继续开放，以上不是组件名称白名单。
- 条目的判据必须对它列出的versions集合成立；集合内只有个别版本验证过时不能整条标supported。精确游戏/组件组合的验证结果不能被组件名字或来源目录代替。

## 4. 错误、样本与接口变更

现有ErrorCode沿用；AcquisitionFailureReason新增catalog_unavailable、catalog_response_invalid必须同时同步TS union、运行时守卫、展示、retryable规则和共享fixture消费。错误不得伪装成空结果。当前前端98/3即该对齐遗漏，属于M0必须关闭的组合失败。

需要新增枚举/可选字段时，后端先写明语义/默认/受影响消费者及精确SHA，前端读取并回应已消费SHA，质量联跑，三者组成一条兼容变更；仅Rust测试通过不能宣布冻结完成。严格未知枚举拒绝继续保留，不能为了通过测试接收任意字符串或删样本。原Ready+conflicts仍是负例，验证、可提交判断和展示须一致。

同一接口使用的code/fixture版本必须绑定：前端不能继续停在旧2A错误集合，同时声称消费了新2B目录。镜像滞后、404/空答、429、坏响应按允许的多来源策略决定回退；源限制和最终结论由后端统一，前端不自行切源重写业务结果。

## 5. M1–M4前置边界与少量关键沟通

- M1创建安装请求由app持有稳定请求去重键、明确目标和安装选项；相同键/相同请求返回同一实例/操作，不同请求不得偷复用。创建后失败与重开继续必须持久化，不由React重建；终态沿既有job，不引入第二业务状态机。
- M2文件选择以source/project/version/file身份、真实兼容及依赖为准；受管清单/收据由app/storage拥有，下载结果不等于安装/启用成功。初始模组和给已有实例加模组共享用例。
- M3包清单拥有游戏/组件事实，默认新实例；M4光影引擎、材质包格式、数据包世界目标分开校验，不把所有资源一律扔进mods。
- 每个里程碑实现前，后端在INTERFACES列最小请求/结果、目标/状态owner、错误/默认/幂等/迁移及消费者；前端确认可消费，质量确认样本。沿上述方向的加法接点可直接推进，不等leader逐小SHA确认；若改变这些语义、不兼容wire/持久格式或职责方向，立即交leader裁定后再扩展。
- 关键沟通只报变化与影响：发布者/输入SHA、变更项、受影响消费者、缺省/兼容、需要对方动作及验收结果。没有直达会话则写INTERFACES及各自CURRENT，不能只留聊天，也不能以未收到leader转发为停工理由。leader负责主动检查关键接点有无歧义，不把责任推给最终测试。
- 每个里程碑首个对外接点都向leader提供一次简短设计/变更摘要，包含尚未确定的语义及双方确认情况；符合本文已定方向的实现可继续，通知不变成逐小SHA审批。偏离方向或有关键歧义时先裁定，不等整包结束才报告。

## 6. 每个接口接点的组合检查

至少覆盖Rust serde/旧缺省→同一fixture的TS运行时消费→Tauri命令名/参数包裹/注册→app错误与业务结果→CLI同语义。目录加入空结果/源失败区别、迟到响应、未知枚举、矛盾支持状态、冲突负例；创建安装加入重复点击/并发/失败后继续。变更只跑受影响链，质量里程碑再做组合，不逐小提交重复全部历史。

架构与接口决策由leader负责，后端是代码定义owner，前端是消费owner，质量负责独立验证；四者职责不可用一次测试通过互相替代。
