# 同一 Release 前台启动差分（2026-12-09）

## 问题及口径

用户观察到同一 Release 首次约 159 MB、关掉再启动约 50–60 MB。第一次的发布物 SHA-256 为 `AFBF44CC…B05E`；原进程已经退出，不能从截图恢复它的窗口大小及存活分配。第二个进程在最小化时私有工作集为 51.3 MiB、私有提交约 184 MiB，恢复前台后分别为约 60 MiB、221–232 MiB。最小化不是第一次与第二次差距的完整解释。

前台对照使用隔离资料、固定发布物及同一机器，保留系统输入法、NVIDIA 驱动和 RTSS，不清空系统预读或显卡缓存。前台由实际 HWND 记录核对；背景数据单列，不替代同尺寸前台。PSAPI 的 PrivateWorkingSetSize、PrivateUsage 与峰值独立采集，QueryWorkingSet 的驻留页和 VirtualQueryEx 的区域类型交叉核对。ETW 只合计采样时刻尚存的提交区间，重叠部分不重复计入；栈含某模块不等于它独占所有分配。GPU 专用内存不是这两个进程计数的加项。

## 从进程创建前开始的对照

| 对照 | 实际观察 |
| --- | --- |
| 原 Release，两套新资料分别首开和重复；WPR VirtualAllocation + GPU 在所有目标创建前就绪，零丢失事件 | 1920×1230 的五个真实前台启动样本，私有工作集峰值约 82–83 MiB，稳定约 66–67 MiB，私有提交约 191–194 MiB。没有按“新资料／再启动”分成两个档位。 |
| 首次执行新链接的 Release（`/VERSION:2.42`，SHA-256 `617C043C…C845`），同一 EXE 再开及同字节新路径 | 首次峰值 80.16 MiB、12 秒约 64.67 MiB；再次为 78.51／66.78 MiB；同字节新路径峰值 78.43 MiB。新的已链接映像不等于系统与驱动缓存全冷。该轮 VirtualAllocation 单独录制的 WPA 预设未导出有效区间，因此此结论来自前台计数和驻留快照，不宣称有独立的分配栈复核。 |
| 同进程、同焦点、从 1920×1230 最大化到 3840×2088 | 私有提交约 194→231 MiB，存活区间里经过 NVIDIA 模块的提交约 47→84 MiB；私有工作集在稳定点约 67 MiB。尺寸会抬高提交，实测却没有复现持续 159 MB 驻留。 |
| 普通权限轮次的可见后台／前台对观 | 没有搜狗模块的后台样本约 39 MiB 私有工作集；有搜狗模块且确为前台的样本约 67 MiB。该比较有焦点与模块集同时变化的混杂，不单独用来证明因果。 |

第一组 ETW 里，经过搜狗输入法的存活提交稳定约 32 MiB、启动峰值约 44 MiB，经 NVIDIA 模块的稳定提交约 45–47 MiB，经 RTSS 的约 6–7 MiB。未将其相加冒充进程的全部私有提交。第二组的固定几何和新映像对照均未复现原截图的高值，因此不能为第一次的额外差额指定根因。

## 已观察到、能消除的预热开销

Win32 会给新窗口关联默认输入法上下文，即使当前还没有文本输入。最小原生窗口试验中，默认窗口显示并获得焦点就加载搜狗；显示前仅解除**本窗口**的关联后，不向空窗口初始化输入法；在试验里显式重新关联默认上下文时搜狗模块正常加载。前后两种空窗口的私有工作集相差约 25 MiB。

实现：原生窗口创建后、显示前先解除本窗口的默认上下文；已有的输入焦点逻辑在真实文本输入就绪时重新关联。不会切换用户输入法，不关闭进程或线程的 IME，不清理工作集；已有组合只会在聚焦的窗口离开文本输入时结算。状态缓存只在 Win32 API 成功时更新。

真正前台的交错 A/B（原 Release、候选、候选、原 Release；1600×1025、DPI 120、同一测试资料及 RTSS）：

| 达到约 7 秒首页稳态 | 私有工作集 | 私有提交 | 启动期间工作集峰值 |
| --- | ---: | ---: | ---: |
| 原 Release，首页打开时已加载搜狗 | 约 64.8 MiB | 168.7–168.8 MiB | 79.9–80.4 MiB |
| 测试候选，首页无文本输入时未加载搜狗 | 39.2–39.4 MiB | 136.1–136.3 MiB | 41.0–41.1 MiB |

收益是“不使用输入法时不提前支付其开销”。使用输入法后不能承诺维持无输入时的数字。实际启动器中手动用搜狗组词、候选及上屏仍待验；原生探针已证明按需恢复默认上下文会加载搜狗，但不替代真正的文本框输入验收。候选未替换稳定版。

## 公开对照

- [Zed #10203](https://github.com/zed-industries/zed/issues/10203) 有 Windows 的 GPUI Release 最小示例约 170 MB、后来回落的报告。关联的 [#12340](https://github.com/zed-industries/zed/pull/12340) 调的是当时 Blade/Vulkan 的描述符初始化，不是现有 D3D11 路径的根因。
- [Windows 默认输入上下文](https://learn.microsoft.com/en-us/windows/win32/intl/input-context)解释了为何没有文本输入的窗口也可能在获得焦点时初始化输入法；[Qt Windows 输入实现](https://github.com/qt/qtbase/blob/dev/src/plugins/platforms/windows/qwindowsinputcontext.cpp)也按接受输入与否解除／恢复窗口关联。[Firefox 的第三方输入法报告](https://bugzilla.mozilla.org/show_bug.cgi?id=2098827)记录了相同的搜狗 TSF 模块出现在应用进程中，但报的是输入兼容性，不是相同的内存故障。
- [Windows 应用启动预读](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/ns-processthreadsapi-override_prefetch_parameter)解释了第一次与后续对磁盘页访问模式可以不同，不证明私有提交会固定相差近 100 MB。

原始证据在本机 `<workspace>/lab/diagnostics/runs/gpui-startup-diff-1209/`：`measured-etw`（时间线、区间、栈），`fresh-matrix`（新映像与路径对照），`ime-native`（窗口关联探针），`ime-gpui-compare`（前台 A/B）。系统级 ETL 不外传。
