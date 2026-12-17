# 交互对照：保留设计的用处

接口相同只证明结果可达。对照时以同一个任务、起始状态、可换用的操作方式和取消后的落点为单位；先看旧设计解决的阻力，再判断新做法能否保住它。静态截图不能证明键盘路径、连续反馈、精确性或草稿与落盘的分界。

## 数值设置与相邻设计

| 旧版入口 | 旧设计为什么值得保留 | 本轮处理和边界 |
| --- | --- | --- |
| [游戏默认值](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src/components/GameDefaultsPage.tsx) · [固定内存](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src/components/FixedMemoryField.tsx) | 自动／固定是同一眼可比较的选择；滑条快速探索，精确输入保留任意合法整数，常用 GiB 值不用换算。容量上限和当下可用量含义不同，切换模式不应忘掉草稿。 | 原生恢复并列策略、双向同步、常用额度、两种容量提示。仍统一走原来的显式保存和容量校验，不因拖动而落盘。 |
| [实例内存](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src/components/NativeVersionOverrides.tsx) | 跟随默认值、由实例自己估算、指定精确额度是三条不同路径。内存条把系统已用空间和游戏计划分配放在同一尺度上，决策不再只靠几个孤立数字。 | 原生同一套输入、保留继承语义与内存比例预览；剩余空间不够时提示，而不是静默修改用户额度。 |
| [下载偏好](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src/pages/NativeSettings.tsx) | 固定并发有自然的有限区间，适合拖动和精确输入；带宽上限用常用 MiB/s 档位＋不限于档位的字节/秒输入。文件与版本列表的来源是平等、独立的选择，放在一起扫一眼就能对照。 | 分别恢复两种组合。常用限速只有六项，不出现搜索框；两种来源宽窗并列、窄窗换行。 |
| [Java / 游戏窗口](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src/components/LaunchPreferenceFields.tsx) | 最低/最高 Java、宽/高都是相互解释的精确值，不适合加滑条；「跟随启动器窗口」要说明用启动时尺寸，而不是永久绑定。 | 成对排列，窄时自然换行；保留精确输入并补上范围和跟随行为说明。 |
| [首页取景与音乐](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src/components/SceneFraming.tsx) | 可直接拖预览图，也可分轴微调；暗度/模糊须在上下文中判断。音量滑条显示单位，取消取景不改首页。 | [原生首页画面](GPUI-HOME-SCENE.md)接入图片取景、同一构图下的效果对照、独立入库和图库管理。[背景音乐](GPUI-BACKGROUND-MUSIC.md)接入本机播放、游戏期间按会话暂停与恢复；手动暂停不会在退出游戏时被覆盖。旧媒体迁入仍待补齐。 |
| [服主启动参数](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src/suite/Startup.tsx) | 可视堆内存与原始 JVM 参数需并存。精确调堆时保住不相关参数；无法识别的写法或与预设冲突时不自动重写；改前预览与真实启动回执分开。 | [原生堆参数编辑](GPUI-SERVER-JVM.md)已接同一草稿、预设冲突反馈、签名套件保存和上次启动回执。真窗实测精确到 4097 MiB，手写选项保持原样；旧原文选项着色及整页 Java 选择对照仍待补齐。 |

后续继续对照：首页便签与身份切换、下载筛选与返回定位、服主配置和交班等。当前表是本轮交互源码核对的范围，不是全量验收；真窗、缩放和动态细节按[桌面验证](UI-VERIFICATION.md)分别记录。
