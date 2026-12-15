# 首发素材：识别用途和再分发权分开判断

## 第六阶段新增素材与现有文件

- [晨曦瞭望塔](../desktop-gpui/assets/daybreak.webp) 使用内置图像生成工具按文字构图生成。没有提供游戏截图、第三方贴图、人物、商标或参照图。原图 2172 × 724，按原尺寸转换为 WebP，质量参数 90。作为本项目的首页背景随源码提供，文件指纹纳入[素材清单](../scripts/public-assets/reviewed-media.json)。它描绘虚构场景，不是游戏实录。
- [六种群系小景](../desktop-gpui/assets/) 与大图同样以纯文字生成，不使用游戏贴图或现有角色。透明图集按等分格打包，单图为 192 × 192 WebP，名称为 `grove`、`glacier`、`blossom`、`mesa`、`forge` 和 `amethyst`。它们为原版实例提供默认封面，不表示世界内容、种子或所在群系。自选图片、整合包图片与加载器专用封面的优先级不变。
- 旧封面目录里的 `SOURCES.md` 和 `scripts/public-assets/generated.json` 记录的是历史替代方案。例如 `crafting_table.png` 的替代图 Git 对象以 `c035c2` 开头，5F 实际文件以 `5a66db` 开头。默认人物纹理及字形也存在类似情况。按文件比对[主线原有材料](../scripts/public-assets/first-public-media.json)和实际构建引用，再针对具体发布方式确认第三方使用条件。不能将两个清单合并视作授权。
- 原生玩家工作区延续用户自己的封面、皮肤、照片、已有预设和 YLMCL 左上角图标。新画面和操作没有从游戏资源包或别的启动器抽取图片。沿用 [Minecraft EULA](https://www.minecraft.net/en-us/eula) 与 [Usage Guidelines](https://www.minecraft.net/en-us/usage-guidelines) 的独立工具与品牌边界，参见[项目声明](../THIRD-PARTY.md)。开发分支不会替发布者确认旧图的独立再分发权。

## 服主端

- `desktop-gpui/assets/observatory.webp` 为本阶段独立生成的方块山谷天文台夜景。与玩家端的晨光山谷分别创作，未导入服务器或玩家的真实世界。
- 命令方块使用自行编写的几何与材质，参照提供的阶梯面板示意图，以 16 格尺度、两侧七灯和顶部五灯构成。[原生着色器](../desktop-gpui/src/command_core/terracotta.hlsl)与[离线路径追踪场景](../scripts/gpui/command-core/bake.py)均无外部纹理输入。`core-clay*.webp` 和 `core-phosphors*.png` 分别来自该场景的环境光组和逐灯光组。`command-core.webp` 与 `core-mini.webp` 由同一原生着色器的定姿输出转码。详细工作流见[离线光照](../scripts/gpui/command-core/README.md)，启动器无需安装 Blender。
- 参考 [Vanilla RTX 画廊](https://vanillartx.net/gallery)中的材质层次和 [LabPBR](https://shaderlabs.org/wiki/LabPBR_Material_Standard) 对高度、粗糙度和自发光的区分。没有打包参考图、原版命令方块贴图或第三方 PBR 材质包。实际新增媒体以[审核清单](../scripts/public-assets/reviewed-media.json)为准。

## 早期候选对照

本页记录公开历史准备期间比较过的替代方案。当前 GitHub 基线 `f48b823` 恢复了原视觉，不能把下文关于替代素材的结论当作对现存原图的授权；见[第三方声明](../THIRD-PARTY.md)。

以 [Minecraft EULA](https://www.minecraft.net/en-us/eula) 与 [Usage Guidelines](https://www.minecraft.net/en-us/usage-guidelines) 为起点。**写明兼容 Minecraft、在界面上标明加载器或呈现社区资源条目，不等于复制 Mojang 的位图、字形或品牌图。** 少量识别图标也要看具体来源和条款；不会只因它具有 Minecraft 视觉辨识度就删除，也不会只因其他启动器用了就视为授权。

| 对照 | 观察与取舍 |
| --- | --- |
| [PCL2 原封面位置](https://github.com/Hex-Dragon/PCL2/tree/93ede5d9e638c99fcec853a9ba1eecd91ceee7f5/Plain%20Craft%20Launcher%202/Images/Blocks) | 方块、加载器图案适合做版本识别，这一做法值得保留；没有查到足以确认 YLMCL 可独立再分发这些特定 PNG 的逐图许可。不以 PCL 的代码或有限分发许可替权利人作判断。 |
| [HMCL 的 Quilt 资产](https://github.com/HMCL-dev/HMCL/blob/712edd5a23f01b21c7dfecbc714e301061da5270/HMCL/src/main/resources/assets/img/quilt.png) / [仓库许可](https://github.com/HMCL-dev/HMCL/blob/712edd5a23f01b21c7dfecbc714e301061da5270/LICENSE) | 上游用少量 Logo 识别加载器；GPL 源码许可不能替加载器的品牌或第三方图形自动取得权利。YLMCL 保留加载器文字与颜色，不复制其图。 |
| [Prism 的分项署名](https://github.com/PrismLauncher/PrismLauncher/blob/develop/COPYING.md) | 对 Batch、Material Design、Oxygen 等图标集分别说明条款，不用一个仓库标签概括所有素材。YLMCL 同样记录具体文件的授权和归属，不借 Prism 的分发实践给任一图片兜底。 |
| [mc-assets](https://github.com/Owen1212055/mc-assets) 与直接抽出的 26.2 资源 | 渲染截图或导出仓库的存在不等于再分发授权。原版皮肤、字体和库存原图不进公开 Git 或发行包；[可在用户本机从明确选定的合法安装读取原版皮肤](../scripts/public-assets/README.md)。 |
| [Adoptium 品牌规范](https://adoptium.net/docs/logo-styleguide/) | “Eclipse Temurin”文字标识仍说明实际提供者；没有将其 logo 作为通用 Java 槽位的默认图标保留。 |

**保留：**原创蓝夜营地、原创物品类别图、原有矿块／像素语言、界面文字与素材插槽、经验证的历史渲染参数和 UV 协议、玩家自己的皮肤和主题；保留 public-domain 字库的上游署名。**替换：**无法在本轮落实独立分发依据的旧封面、品牌图、背景、旧图标、官方默认皮肤和字形位图。现有皮肤保存、导入、账户获取、装饰层、经典／纤细、名牌和各类背景交互不重做。

将来如果能证明某个特定原图、Logo 或截图在目标分发方式下获得授权，可以按文件恢复，不必回滚架构或放回整个历史素材包。未审核的旧截图和画稿保留在内部仓库；它们还须过隐私审查。其余待确认项见[公开清单](PUBLICATION.md)。
