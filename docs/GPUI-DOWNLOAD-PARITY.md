# 下载中心：任务与证据

[任务历史](../desktop-gpui/src/transfers/history.rs)按名称和状态在全部保留记录中查找，匹配后再分页。运行中的传输仍可见。进入详情后返回，保留当前搜索和页码。任务重试会产生新的执行编号，旧详情上的控制和补件请求不能落到后来的一次执行。用[历史回放](../scripts/gpui/task-history-replay.mjs)核对翻页、失败与中断、空结果和重置。

用户反馈不是少了一个菜单，而是无法从正常入口完成「浏览 → 精确选择 → 确认目标 → 提交或取消 → 找回收据 → 返回浏览」。界面返回要保留查找条件；重开后的任务状态以共享所有者为准，不能靠窗口存活。

[旧窗口路径探针](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/scripts/gpui/reference-download.mjs)与[原生窗口探针](../scripts/gpui/verify-download-center.ps1)可对照。回环[链接下载](../scripts/gpui/verify-download-link.ps1)验证 SHA-1 与删除任务记录时保留文件；目录探针不等于受限来源真实网络通过，也不证明真实游戏启动。架构对照以[接口所有者](INTERFACES.md)和[历史实测原件](archive/README.md#2026-12-07-智能体上下文基线)为准，字面命令清单不算覆盖率。
