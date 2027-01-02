# GPUI 的更新与公告

玩家端「设置 → 通知与维护 → 更新与公告」可分别订阅 Minecraft 正式版与快照、发行者提供的启动器新版，以及不提醒／仅重要／全部公告。可以马上检查，也可以只依靠自动检查。未填写发行者通知源时，Minecraft 版本查询照常运行；界面明确说明没有检查启动器版本和公告，不把失败显示为没有更新。

发行者应提供 `ylmcl-notices/1` JSON，界面可复制示例。可选通知源只做版本提示，**不**下载或执行更新。带发行公钥的构建另有[官方更新面板](RELEASE.md)，独立检查 GitHub Releases 的签名清单。应用仅显示标题和纯文本，不渲染公告 HTML、图片、链接或脚本。错误和其他来源的成功结果可以同时显示。

## 实现边界

- Minecraft 正式版和快照共用 `AppService::list_versions` 和已选版本清单来源，从实际发布时间中各取最新。发行者清单复用 `AppService::read_workspace_feed` 的 HTTPS、无 URL 账号密码、不跟随重定向、超时和 64 KiB 边界；版本使用共享的 `ProductVersion` 比较。旧壳默认入口和存储不变。
- 订阅状态和已见记录归玩家工作区实体所有，保存在当前资料的 `native-desktop/notices.json`。关闭所有订阅时不创建周期任务；启用时，启动或置回玩家工作区后到期再查，然后每四小时检查一次。变更订阅、移除条件或进入服主工作区会取消旧查询，不用高频轮询。正式版、快照和公告分别建立首次自动基线；启动器有更高版本可以在首次检查提示。切换发行者清单会重建发行者项目基线，不重置 Minecraft 历史。
- 按 [GPUI 的后台任务讨论](https://github.com/zed-industries/zed/discussions/52809)区分 I/O 与实体更新，用 Tokio 执行请求，在 GPUI 实体上下文消费结果。提示通过 [GPUI Kit 的窗口通知层](https://gpui-kit.com/docs/components/notification/)显示，不抢前台、不发系统级通知。维护页本身可以折叠，避免长公告挡住资料位置和迁移等入口。
- [JSON 设置备份](GPUI-PREFERENCES-BACKUP.md)可迁移通知开关；订阅地址与已见记录留在各自资料中。需要关闭提醒并清除本机发行者通知源，可走「分组恢复默认 → 通知订阅」，不影响首页布局订阅。

定向检查：`cargo test --manifest-path desktop-gpui/Cargo.toml --features headless-ui --locked notices::tests`。覆盖发行者的分档、版本比较、去重与损坏项目隔离，首次基线／来源切换／写入冲突，及回环下真实 `AppService::list_versions` 工作、发行者缺失时独立查询。Windows 真窗和联网结果另记在当前交接。
