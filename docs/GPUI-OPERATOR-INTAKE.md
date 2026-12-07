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
