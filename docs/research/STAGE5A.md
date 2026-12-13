# 5A 设置与个性化

## 从任务看入口

[HMCL 的 Java 选择说明](https://docs.hmcl.net/faq.html)把全局游戏设置和特定实例区分开。YLMCL 保留逐项跟随，方便只调整窗口或内存。实例设置里的“查看全局默认值”进入全局编辑。实例高级选项显示 LaunchDefaults::effective 解析的策略，保存后生效。自动内存按草稿预估，启动时会重新计算。最终 Java、GC、堆大小还取决于运行环境、版本与手写参数，实际启动以启动记录为准。

- JVM 和游戏参数各自选择跟随、清空、独立。缺省跟随，空数组屏蔽全局自定义参数，独立列表每行一个参数。选回跟随并保存会移除覆盖，以后全局修改会传递到本实例。游戏元数据参数、内存和 GC 的原有优先规则保留。
- “仅本次启动”填写 Java 可执行文件或内存，留空项取已保存配置。受理时清空输入。缺 Java 后选择下载或强制使用其他 Java 会取代临时 Java，保留本次内存。下一次普通启动没有临时值。
- “复制与批量调整”从当前实例选择一个或多个目标，预览后逐个保存。只复制内存和窗口模式（含尺寸与跟随状态），也可改为统一跟随。跳过无变化的目标。各实例独立提交，冲突会提示，已成功的实例保留结果。

[PCL2 个性化页](https://github.com/Meloong-Git/PCL/blob/main/Plain%20Craft%20Launcher%202/Pages/PageSetup/PageSetupUI.xaml.vb)提供入口显隐与临时强制显示。现有 player_chrome 已支持导航勾选、F12 临时显示、Ctrl+, 和快速前往，首页布局、标题图片、图库取景与音乐播放也已有独立入口。本批补齐迁移，不增加另一套开关。

## 换机与独立恢复

先导出媒体包和设置 JSON。新机先迁入媒体，再预览导入 JSON，确保首页与标题图片能按编号关联。素材同编号跳过，缺副本时原机导出失败并提示重新关联。图片、音乐分库提交，单库失败请按结果补迁。设置 JSON 含下载目录等本机偏好，分享前检查隐私。新增分类资源来源、智能调优和进程优先级。旧 JSON 未提供时保留本机值。账号、密钥、Java 路径、任意命令和自定义参数不随设置包迁移。旧版严格解析器可能不认识新增字段，换机使用本版或更新版本。

媒体包使用 YLMCLMEDIA1，前 12 字节为 ASCII 标记及换行，之后是 4 字节小端无符号清单长度、UTF-8 JSON、依次排列的 pictures 和 tracks 原始字节。每项 bytes 表示长度，0 表示旧版缺失项。scene 和 music 保存取景和播放偏好。无需安装启动器即可使用下面的 Python 3 示例恢复到新目录。保留原名对照清单，避免把包内名称作为路径。

```python
import json, pathlib, struct
with open("ylmcl.ylmcl-media", "rb") as src:
    if src.read(12) != b"YLMCLMEDIA1\n":
        raise ValueError("format")
    size, = struct.unpack("<I", src.read(4))
    if not 0 < size <= 262144:
        raise ValueError("manifest")
    raw = src.read(size)
    manifest = json.loads(raw)
    out = pathlib.Path("recovered")
    out.mkdir()
    (out / "manifest.json").write_bytes(raw)
    for kind, limit in [("pictures", 24), ("tracks", 96)]:
        for index, entry in enumerate(manifest[kind]):
            length = entry["bytes"]
            if not 0 <= length <= limit * 1024**2:
                raise ValueError("size")
            data = src.read(length)
            if len(data) != length:
                raise ValueError("truncated")
            if length:
                (out / f"{kind}-{index}").write_bytes(data)
    if src.read(1):
        raise ValueError("trailing data")
```

## 定向复验

在 desktop-gpui 下运行 `cargo test --locked --features ui-replay --bin ylmcl-gpui -- settings:: preferences::`。另设 YLMCL_COMPAT_JDK 指向 JDK 17，运行 `cargo test --locked --features ui-replay --bin ylmcl-gpui -- --ignored launch_java::`，使用隔离的合成游戏入口检查 Java 恢复、本次堆上限与持久配置。该夹具不验证进世界。
