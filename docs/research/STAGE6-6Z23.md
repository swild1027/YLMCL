# Stage 6 6Z23　将熟悉的快捷键带到另一份游戏

在游戏库打开目标游戏，进入「概览 → 继承快捷键」。成功安装或导入整合包的任务详情也有同一入口。先退出目标游戏，选择来源，展开分组查看「当前 → 继承后」。可以只选一项。核对后才写入，再次打开面板可以撤销最近一次继承。来源和首页选择保持不变。

还没有配置时，可以只记住来源。首次启动并退出后，再打开面板会重新比较，需要人确认才写入。来源偏好只在启动器资料区保存两个实例 ID，可以忘记。这样不会抢先建立文件，影响 [YOSBR](https://modrinth.com/mod/yosbr) 等整合包初始化机制。

## 首版范围

| 来源 | 处理范围 |
| --- | --- |
| Minecraft 标准按键 | [options.txt](https://minecraft.wiki/w/Options.txt_%28Java_Edition%29) 中两边同名的现代键盘、鼠标、未绑定条目。包括用标准系统注册的模组动作 |
| [Litematica](https://github.com/sakura-ryoko/litematica/blob/26.3/src/main/java/fi/dy/masa/litematica/config/Configs.java) | 投影 Hotkeys |
| [Tweakeroo](https://github.com/sakura-ryoko/tweakeroo/blob/26.3/src/main/java/fi/dy/masa/tweakeroo/config/Configs.java) | GenericHotkeys、TweakHotkeys 和 DisableHotkeys |
| [MiniHUD](https://github.com/sakura-ryoko/minihud/blob/26.3/src/main/java/fi/dy/masa/minihud/config/Configs.java) | GenericHotkeys、InfoHotkeys、RendererHotkeys、StructureHotkeys |
| [Item Scroller](https://github.com/sakura-ryoko/itemscroller/blob/26.3/src/main/java/fi/dy/masa/itemscroller/config/Configs.java) | Hotkeys |
| [MaLiLib](https://github.com/sakura-ryoko/malilib/blob/26.3/src/main/java/fi/dy/masa/malilib/MaLiLibConfigs.java) 及上述模组 | 设置菜单入口及已知分组中 [嵌套的 hotkey](https://github.com/sakura-ryoko/malilib/blob/26.3/src/main/java/fi/dy/masa/malilib/config/options/ConfigBooleanHotkeyed.java)，保留 enabled 和其他配置 |

私有配置需要两边各有唯一启用的相应模组和 MaLiLib，且对应设置已经存在。匹配依据是文件、分组和操作的内部标识。参考 [旧版按键定义](https://github.com/sakura-ryoko/litematica/blob/1.21.4/src/main/java/fi/dy/masa/litematica/config/Hotkeys.java)、[新版按键定义](https://github.com/sakura-ryoko/litematica/blob/26.3/src/main/java/fi/dy/masa/litematica/config/Hotkeys.java) 及 [MaLiLib ScanCodes](https://github.com/sakura-ryoko/malilib/blob/26.3/src/main/java/fi/dy/masa/malilib/util/input/ScanCodes.java) 识别部分鼠标、小键盘等别名。按目标键名特征和游戏版本选择输出拼写。不能转换整个组合时跳过。没有按操作中文名猜测不同模组的语义对应。

只改变按键组合。目标的按下或松开、顺序、额外按键、触发环境及开关保留。参考 [触发规则](https://github.com/sakura-ryoko/malilib/blob/26.3/src/main/java/fi/dy/masa/malilib/hotkeys/KeybindSettings.java) 提醒同键和部分组合包含关系，明确互斥的游戏内和界面环境可以共存。提示不能覆盖未知模组的运行时拦截。只对部分已知常用默认值提出预选建议，不能断定某个默认值是否由玩家主动设置。没有把所有键位作为个人方案永久索引。

## 写入和恢复

- [引擎](../../crates/ylmcl-app/src/keys.rs) 使用实例实际的隔离布局。两边共用可写目录、目标为共享的外部根、目标配置是硬链接或存在不安全的下级链接时停止。请同时关闭通过其他启动器或外部程序运行的目标游戏。
- [解析](../../crates/ylmcl-app/src/keys/parse.rs) 仅替换识别出的原始值区间。未知字段、其他设置、换行和未选条目保持原样。遇到损坏的已识别配置、相关对象重复键时拒绝。单文件按 2 MiB 限制，单侧最多 4,096 项，组合最多 8 键。
- [提交](../../crates/ylmcl-app/src/keys/store.rs) 在后台重新读取并核对两边，取得目标游戏及设置锁，分文件核对当前摘要。修改和最近一次撤销记录经同一个可恢复事务发布。撤销记录在目标游戏根的 .ylmcl/keybinds 下，只记录改动的原始按键值、文件摘要和目录归属。撤销不依赖来源继续存在。相关文件被游戏重新格式化也可能触发保守拒绝。
- [GPUI](../../desktop-gpui/src/player/keys.rs) 仅在用户进入时读取。没有新服务、注入或后台扫描。未实现第二阶段的多套个人方案、导出分享、未识别模组的私有格式或不同动作之间的自动映射。

## 验证

[后端样本](../../crates/ylmcl-app/src/keys/tests.rs) 覆盖同名游戏、跨版别名、组合键、取消绑定、冲突、未知键、重复键、停用模组、过期预览、目录替换、硬链接、写入租约、重开后撤销及撤销冲突。[原生回放](../../scripts/gpui/key-inheritance-replay.mjs) 使用新建隔离资料、测试 JAR 元数据和本机回环安装夹具，可传入 first、light、changed、partial 或 compact。核对 6 个文件的 11 项差异、单独选中 3 项、首次运行记住来源、确认时修改配置、900 × 620 和浅色主题，逐字节验证恢复和来源不变。

应用库 391 项、玩家和本地版本集成 19 项、桌面 161 项通过。应用库和桌面分别有 16、25 项默认忽略，未计入通过数。Clippy 按警告即失败核对应用与桌面。另做原生工作区回归和无回放功能的优化构建窗口启动、退出、程序配对及本地验收签名检查。没有加载真实玩家存档、真实客户端或全部模组发行版，不宣称游戏内所有触发条件都已验证。
