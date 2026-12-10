# 公开默认素材

`generate.py` 只读取同目录的 `font8x8_basic.h`，不读游戏安装、历史图片、用户皮肤或任何品牌素材。它生成默认封面、山谷、通用 Java 图标、应用图标、两种皮肤模型的预览纹理、名牌字形与一个合成 EXIF 测试夹具。产物及 [SHA-256](generated.json) 跟随源树；Redistribution 的项目级许可证仍由所有者决定。

- 字形来自 [font8x8 固定提交的基本字库](https://github.com/dhepper/font8x8/blob/8e279d2d864e79128e96188a6b9526cfa3fbfef9/font8x8_basic.h)，上游声明为 Public Domain，原头部归属保留。其余生成素材不使用任何第三方图像。
- 仓库另有 YLMCL 原创的蓝夜营地 SVG 与物品分类 SVG，不需要重新生成。上游 GPUI 的 EXIF 示例照片不随这份候选分发，测试换用合成的黑白 JPEG。

在 Python 3.13 环境安装 Pillow 12.2.0 后，运行 `python scripts/public-assets/generate.py --check` 可复核生成结果；不加 `--check` 才会重新写出素材。应用的日常构建直接读提交过的文件，不需要 Pillow，也不访问网络。

`reviewed-media.json` 记录对此发布树确认过来源的图片及少量构建、测试二进制的 Git 内容指纹。改素材时同时提供来源和分发依据，核对后更新该清单；仅改文件名、用旧图覆盖同名文件或只提取旧分支的补丁，不会自动通过 CI。

想在本机预览原版皮肤的玩家，可显式从自己的合法 Java 26.2 安装读取一张：

```powershell
python scripts/public-assets/read-local-preview-skin.py '<自己的 26.2.jar>' '<仓外已有目录>/local-preview.png' --model wide --skin steve
```

在启动器已有的皮肤导入入口选该 PNG，选择对应模型。工具离线核对官方 JAR 摘要，只读指定的 64×64 成员，不改游戏、不覆盖文件、拒绝写入 Git 工作树。其他 Minecraft 版本以及默认项自动取图不在本工具范围内。提取的官方图像只供本机使用，不属于 YLMCL 发布内容。
