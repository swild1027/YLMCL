# 原生服主：接入与建服

新建和任务不借用当前选中的服务器作为写入目标。接入的识别与正式登记、完成后的选择、加入维护与实际安装分别需要自己的回执。EULA 和真实数据上的写入由用户选择。

## 本轮证据及边界

[原生真窗脚本](../scripts/gpui/verify-intake.ps1)验证签名套件内两份目录的识别、取消和登记；原版和 Paper 版本筛选、Modrinth 搜索、精确发行版选择及返回保持。任务入口用历史任务夹具核对「管理这台服」，没有替用户同意 EULA、实际提交建服或执行全套暂停/停止。

## 建服任务交接与重开

- 桌面先写本机任务记录，准备来源和 Java；签名管理器认领任务后，只返回“已接管”，后台继续执行。旧的协议查询仍返回 `1`；新版可通过描述查询协商短回执，连接旧签名套件时继续使用旧的同步交接。同步等待不能用超时硬切来冒充安全退出：[Tokio 的 Runtime 关闭语义](https://docs.rs/tokio/latest/tokio/runtime/struct.Runtime.html#shutdown)明确区分了可取消异步任务和已经运行的阻塞工作。
- 管理器接管后持有任务租约，独立维护原任务进度和结果；桌面离页、关闭或重开不改变任务代次。进行中的任务阻止管理器空闲退出或套件被切换。只有所有者确实消失才标成中断；若已发布目录属于原任务，显式继续时复用它，只补登记。
- 原生窗口重建时，服主接入页重新绑定读回调所在窗口，保留已有草稿与任务记录，不向旧窗口投递新的任务读取。

**实操边界。** 在独立资料中用签名 QA 套件、假设为发布阶段中断的目录夹具验证：用真实 GPUI 窗口看到“上次创建中断”，点“继续创建”；在登记互斥锁仍占用时关闭桌面，桌面退出后管理器继续持有第 2 次任务并完成登记。重开后读回同一服务器，保持离线，资料中只有一条登记，保留夹具核心及 `eula=false`。未实际接受 EULA、下载 Minecraft 服务端核心、启动 JVM 或验证暂停下载的全套实操。锁和窗口及签名测试管理器都已清理。

定向回归：`cargo test --locked -p ylmcl-server-suite -p ylmcl-suite-ipc creation`。用于独立重建真窗夹具的忽略测试为 `cargo test --locked -p ylmcl-desktop-host prepare_creation_recovery_qa -- --ignored --nocapture`；需要独立的 `YLMCL_CREATION_QA_ROOT`、签名的 `YLMCL_CREATION_QA_SUITE` 及构建时对应的 `YLMCL_SUITE_PUBLIC_KEY`。夹具不启动管理器或游戏，窗口验收完按 [清理规范](UI-VERIFICATION.md)退出。

## 资源下载与待执行改动

[下载实测脚本](../scripts/gpui/verify-operator-downloads.ps1)在隔离资料下载并校验真实 Modrinth FerriteCore（Fabric 1.20.1），加入待执行改动，确认未直接安装到服务器目录。移除下载库副本不删除计划材料。未据此签字实际维护、数据包安装、CurseForge 权限或完整依赖链。[共享协议与入口](INTERFACES.md#可选服主控制台) · [完整实操原件](archive/README.md#2026-12-07-智能体上下文基线)。

## 试恢复副本与正式服草稿

在本机测试副本的「配置与扩展 → 待执行改动」，可把一个 `plugins/` 下的插件 JAR 或插件目录内的文本配置带回原正式服。继承旧版 `maintenance-page.js` 的分工：试恢复只提供独立副本；把验证过的内容加入草稿不是发布，也不迁入世界、独立端口或整服配置。确认窗列出源副本、正式服名称和目录以及目标文件，确认后留在副本，正式服可显式打开。

原生通过 `promotionDraft` 读取目标草稿修订，以同一签名管理器的 `promote` 加入一项。正式服身份来自副本的来源登记，不由输入框指定。管理器复核原备份、源副本的停服租约、目标草稿修订和待办冲突；JAR 与正式服作基线比对时使用将进入草稿的同一份复制件。旧壳的 `promote` 请求仍兼容；新壳连到不支持修订核对的旧套件时提示更新，不降级成盲写。

**真窗实操。** 用相同的合成配置分别走旧 WebView 和新版 GPUI 前台：旧版从「提交到正式服维护」入草稿；新版先核对并取消，输入保留且没有草稿文件，再确认并打开原正式服，实际看到一项待执行改动。两边草稿的配置字节一致，正式服原文件哈希均不变，未执行维护、启动 JVM 或打开游戏。最终候选另外核对来源备份编号、空清单的「管理已安装扩展」及「去下载中心」，进入下载中心仍指向原副本。真窗只验了提交配置，JAR 由管理器回归覆盖。证据在仓外 `lab/diagnostics/runs/gpui-native-pilot/trial-promotion-parity/`：`legacy-after-submit.json`、`after-cancel.json`、`after-submit.json`、`delivery-navigation.json`。新旧测试窗口和专用进程均已退出。

### 记录进游戏核对

试恢复副本的运行概况在来源信息下单独显示本次就绪回执与人工结果。只有签名管理器返回对应运行的就绪回执，才可填写进游戏后核对的内容；即使副本已停服，仍可记录这次试运行的结果。记录绑定副本 ID 与运行代次，不因重新开服或切换选服而挪用。原备份下列出的试恢复副本也使用实际的人工记录状态，不再把带时间和备注的回执当成布尔值。

仅在服主工作区打开本机副本的运行概况时，原生才随已有状态读取请求 `includeTrialEvidence`；旧签名套件可回退到同源 `runEvidence`。记录复用 `confirmWorldCheck`；新版请求遇到同一次的既有记录时，同内容重试返回原回执，不覆盖其他人填写的备注。旧客户端仍可发送原有请求。不能把副本创建、启动或服务端报告就绪写成已实际进游戏。

管理器回归：`cargo test --locked -p ylmcl-server-suite trial_world_check`，覆盖未就绪／非副本拒绝、相同备注重试、已有备注不覆盖和上一轮记录不带入新一轮。使用合成就绪文件，不运行 JVM。

**实操边界。** 旧 WebView 真窗使用合成就绪记录填写并提交备注；同一资料由 GPUI Release 前台打开，原生概况读回旧壳保存的同一段备注、就绪时间和记录时间三项，原正式服的备份页实际显示该副本「服主已在游戏中核对」。另用 GPUI Kit 无头操作真实表单，先取消确认不写入，再填写、提交并从签名管理器读回本轮代次和备注。可用现有签名夹具，给副本添加 `jar` 标为 `fixture-no-jvm.jar` 的合成启动记录及对应就绪回执，随后在仅测试资料上设置 `YLMCL_OPERATOR_QA_PROFILE`，执行 `cargo test --locked --manifest-path desktop-gpui/Cargo.toml --features headless-ui --bin ylmcl-gpui trial_world_check_uses -- --ignored`。证据在仓外 `lab/diagnostics/runs/gpui-native-pilot/trial-world-check-parity/`。没有运行真实客户端、服务端或进世界；单独区分用户的实际判断。

定向回归：`cargo test --locked -p ylmcl-server-suite reviewed_trial_promotion`。测试走登记、整服备份、试恢复和草稿，覆盖配置、JAR、同编号重试、过期修订、已有待办、运行中副本租约和整服设置拒绝；无需 EULA，也不运行 JVM。真窗夹具可用 `cargo test --locked --manifest-path desktop-gpui/Cargo.toml prepare_trial_promotion_fixture -- --ignored --nocapture` 重建，需独立的 `YLMCL_OPERATOR_QA_ROOT`、QA 签名套件 `YLMCL_OPERATOR_QA_SUITE` 和对应 `YLMCL_SUITE_PUBLIC_KEY`，只用本地合成资料。

## 关联本机客户端并直连

在本机服的「运行 → 工作台设置」选择已安装实例，单独保存或放弃关联草稿，不动玩家设置或其他服主偏好。候选和玩家实例库使用同一读取及安装恢复路径，隐藏的实例不可绕过入口启动。超过 15 个可选客户端才显示搜索，长列表按可见范围渲染。运行概况会区分未就绪、未安装和 MC 版本不匹配，并提供返回关联的入口。服务端正式就绪后，只有匹配客户端可启动并连接；启动进度、Java 缺件续接和诊断沿用普通游戏启动流程，不要求先切回玩家页。

原生向签名管理器核对这台服的关联、运行代次和进程启动时记录的端口，再通过共享 `LaunchRequest.local_server_port` 连接 `127.0.0.1`；准备 Java 后继续时也会重新检查。旧套件不认识新查询时仍使用原有状态、详情和偏好接口。新版写入关联时带草稿基线，签名管理器只改 `clients`，拒绝过期保存。旧壳也改用规范的 `game` 组件 ID 判断版本，兼容既有 `minecraft` 别名，有运行端口时优先用该端口。

**证据。** 实际前台看过旧 WebView 的关联设置和 GPUI 的空态、设置、勾选与放弃；放弃后磁盘仍为零关联。用真实 GPUI 工作区及签名套件运行[两份合成 Java 夹具](../fixtures/gpui-local-client/README.md)，实际保存两项、停服时拒绝启动、就绪后拦截错版、从概况启动匹配项并建立真实回环连接；连接见证写入了本次服务器端口，玩家的普通自动连接设置及服务端配置没变。另通过签名管理器定向回归验证过期关联、运行代次、启动后改盘不改变当前端口。启动兼容矩阵中的真实 JVM 也验证了单次回环覆盖和下一次普通启动恢复原地址。不是 Minecraft 登录或进世界验收。证据在 `lab/diagnostics/runs/gpui-native-pilot/local-client-join-parity/`。
