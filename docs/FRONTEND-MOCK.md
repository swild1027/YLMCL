# 前端预览与 mock 边界

本轮只实现独立于后端的前端界面、展示模型和 mock 交互。真实数据接入等待第 16 轮契约 v1；本文件**不是 IPC 协议**，不承诺 command 名称、事件字段、DTO、版本兼容或后端返回格式。

## 分层

`frontend/src/lib/types.ts` 描述 UI 当前需要展示的实例、下载任务、资源、设置与玩家资料。`gateway.ts` 提供前端内部的异步 mock 数据访问，`store.ts` 维护可订阅快照。页面不直接访问真实文件系统、网络下载管线、游戏进程或认证服务。

`runOperation(operation, input)` 中的操作名只是本轮 mock 分支标识，不对应 Tauri command。preview模式没有业务 `invoke`，也没有模拟原生服务存在的自动回退；真实 Tauri API 用于原生窗口控制，以及用户要求的皮肤专属目录/提供方网站跳转。皮肤 PNG 选择只在前端解码和本地保存，不调用认证或皮肤上传服务。

## mock 数据与副作用

| 场景 | 本轮行为 | 真实副作用 |
| --- | --- | --- |
| 实例新增/修改/收藏/删除 | 更新本地演示配置，刷新可见列表 | 不安装或删除游戏文件 |
| 启动实例 | 展示模拟反馈 | 不启动进程 |
| 下载任务暂停/恢复/取消 | 更新演示任务状态 | 不传输文件 |
| 资源检索/筛选/安装 | 操作本地示例目录与 mock 流程 | 不调用 Modrinth/CurseForge |
| Java 扫描/添加/安装 | 显示示例运行环境、保存表单偏好 | 不扫描或安装本机 Java |
| 备份/恢复/回收站 | 更新工具页的演示条目 | 不访问、覆盖或移动真实文件 |
| 日志与诊断 | 显示明确标识的示例日志、诊断报告 | 不读取文件、不上传日志、不执行真实分析 |
| 账号管理与在线登录 | 多资料新增/切换/移除，设备授权流程预览、人物名牌更新 | 不认证身份、不保存密码/令牌 |
| 设置 | 保存前端演示偏好，主题与减少动态效果直接生效 | 不改 Rust 内核配置 |
| 原生窗口 | Tauri 核心窗口 API | 可拖动、最小化、最大化、关闭真实窗口 |

Java、备份、回收站与日志示例仅用于当前页面的交互演示；页面卸载后会重置。持久演示数据与真实 Minecraft 配置完全隔离。

## 旧版功能参考范围

仅参考旧启动器**功能与目的**，没有沿用旧界面设计、布局、配色、架构或性能实现。只读依据如下：

| 功能目的 | 旧版来源 | 新前端对应入口 |
| --- | --- | --- |
| 启动、实例独立 Java/内存/JVM 设置、克隆、校验、导入导出 | `../ylmcl_work/src/YLMCL.UI.Pages/VersionsPage.cs:457`、`InstanceSettingsDialog.cs:66` | 实例管理与实例操作 |
| 全版本与快照、加载器、模组/整合包/资源包/数据包/光影筛选 | `../ylmcl_work/src/YLMCL.UI.Pages/DownloadPage.cs:139`、`:249` | 资源浏览与新建实例流程 |
| Java 检测、手动路径、Java 8/16/17/21/25 安装、按游戏匹配 | `../ylmcl_work/src/YLMCL.UI.Pages/JavaPage.cs:44`、`:57`、`:128`、`:191` | Java 管理 |
| 离线、LittleSkin、微软正版账户 | `../ylmcl_work/src/YLMCL.UI.Dialogs/AccountDialog.cs:87`、`:95`、`:103` | 玩家资料与登录 mock |
| 备份、回收站、日志、崩溃诊断 | `BackupManagerDialog.cs:52`、`CrashReportDialog.cs:76` | 工具页 |
| 多游戏目录、自动内存、下载来源/限速/代理、日志入口 | `../ylmcl_work/src/YLMCL.UI.Pages/SettingsPage.cs:124`、`:190`、`:347`、`:835` | 设置与后续功能核对清单 |

这些是功能来源和入口对应关系，不代表本轮已实现旧版的真实业务能力或 100% 功能对等。模块启停/冲突检测、多目录扫描、认证续期、恢复校验和真实下载等仍要在后续契约和实现阶段逐项验收。

## 原生壳

`frontend/src-tauri` 是独立 Tauri v2 壳，没有注册业务命令。皮肤导航增加官方 opener/fs 插件，权限只放行专属皮肤子目录的创建/打开及提供方管理页，细节见 `FRONTEND-SKINS.md`。主窗口 1280 × 820，最小 900 × 620，不透明无系统装饰；能力限定给 `main`。开发 CSP 仅额外允许本机 Vite/HMR，生产 CSP 不开放远程资产或远程网络。

配置与窗口权限依据 [Tauri 配置参考](https://v2.tauri.app/reference/config/)、[Tauri 核心权限参考](https://v2.tauri.app/reference/acl/core-permissions/)。

2026-10-30更新：本文只描述preview语义。native模式已增加四命令TauriGateway和直连AppService的薄壳，实际任务状态已验证；范围及限制见frontend/NATIVE-RUNBOOK.md。
