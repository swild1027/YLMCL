# 衣柜与人物预览

## 第六阶段 · 收藏和换装

- 用「收藏当前造型」保存此刻显示的皮肤，也可把皮肤 PNG 拖进窗口选「收藏到衣柜」。直接拖入已打开的衣柜会进入试穿。选择经典或纤细手臂、输入名称，保存后才会产生一张收藏。收藏、当前已穿戴的皮肤、仅在启动器显示的预览和自动同步历史相互独立。
- 选择收藏后在「穿给」选择目标。试穿的名牌会跟随目标改变，启动器选中的账号保持原样。离线皮肤按角色 UUID 保存在本机，相同的离线身份共用皮肤。它不会向服务器上传，也不保证在游戏内可见。
- 微软账号前往 [Minecraft Java 皮肤设置](https://www.minecraft.net/msaprofile/mygames/editskin)。LittleSkin 前往[上传页](https://littleskin.cn/skinlib/upload)，也可以直接到[站点衣柜](https://littleskin.cn/user/closet)。点击按钮才将本地路径放到剪贴板并打开系统浏览器。在网站核对登录角色，按模型类型选择，在文件选择框粘贴路径。上传、积分、可见范围和最终穿戴由玩家在对应网站决定。[LittleSkin 用户手册](https://manual.littleskin.cn/newbee/textures)说明了上传与衣柜的关系。交接不在本机写入虚假的在线穿戴结果。
- [收藏实现](../crates/ylmcl-app/src/appearance/wardrobe.rs)使用启动器资料区下的 `skins/wardrobe`。文件以 ` - classic.png` 或 ` - slim.png` 结尾。直接复制这些文件就能独立迁移，保留后缀可恢复模型。同名不同内容自动分开保存。支持在文件管理器中整理，回到窗口刷新。保留原文件字节，单个文件最大 4 MiB。支持标准皮肤、经典 64×32 和最高 1024 像素宽的等比例高清 PNG，每次读一页。试穿使用现有 64 像素人物网格。离线本机保存沿用 256 KiB、宽 64 像素的限制，Minecraft 官网交接只提供标准宽度，高清文件可以保留原图。
- 分配前重读文件、比较摘要并在身份锁下核对角色。测试覆盖重名、无效文件、账号移除或改名、配置独立、复制到新资料区及非活动身份读回。窗口回放使用无凭据的独立资料，验证两种网站的目标与操作标签。另用 [GPUI 测试平台](../desktop-gpui/src/portrait/collection/tests.rs) 点击两种网站按钮和 LittleSkin 衣柜入口，在内存里核对打开的 URL、粘贴路径和原始 PNG。替换图片后再次点击，URL 与剪贴板保持不变。未操作真实浏览器、用户剪贴板或在线服务。

## 早期账号皮肤与 Java 26.2 第三人称预览

**公开候选边界：** 下面的 2026-11-07 记录是历史验证；当前随包默认皮肤为原创预览纹理，字形来自 public-domain font8x8。未打包 Mojang 纹理或字形。模型、投影、UV、本地导入和在线皮肤接口未因此改变。[素材来源](../frontend/public/minecraft/SOURCES.md)

## 2026-11-07：左下物品栏人物

左下人物已与下述世界预览分开：复用同一网格/纹理和渲染器，但使用官方26.2物品栏的正交投影、`atan(offset/40)`鼠标曲线、身体/相对头部20倍角度及头俯仰−20倍，移除世界名牌。屏幕坐标按 GUI 缩放归一化；位置变化只经过渲染器的一层 RAF，空闲不绘制。

来源核对 `InventoryScreen.extractEntityInInventoryFollowsMouse`、`GuiEntityRenderer.renderToTexture`、`Lighting.ENTITY_IN_UI`；数值随 `frontend/public/minecraft/26.2/evidence.json`保存。大预览保留 orbit 相机和世界名牌，不把它们用于物品栏。真实原版同条件逐像素对照仍未完成，不宣称图像完全一致。以下原文是早期世界预览证据。

用户指定的基准是 **Java 26.2 默认资源包、站立玩家**。现已移除 CSS 立方体/DOM 名牌，改为共用深度缓冲和透视矩阵的 WebGL 2 渲染。原版客户端资源与关键参数已核对；**尚无同相机、同光照的实际原版截图逐像素对比，严格的“一模一样”验收仍未通过**。

## 原版规则与可复核依据

来源为 Mojang 官方 26.2 client，SHA-1 `2dc72797acbc1b63fc16a11c4ac393605f453754`。检查官方 manifest 后下载并校验，检查未混淆类的字节码与客户端资源；未把完整客户端加入产品。`frontend/public/minecraft/26.2/evidence.json` 记录方法名与数值，原版素材核验曾用于内部对照；原始纹理与脚本不随公开候选分发。

| 规则 | 当前实现 | 原版依据 |
| --- | --- | --- |
| 人物缩放 | 0.9375，模型像素为 1/16 世界单位 | AvatarRenderer.scale、LivingEntityRenderer.submit |
| 站立模型 | 经典/纤细手臂、原版立方体尺寸/枢轴、帽层膨胀0.5像素、衣服层0.25像素；固定age=0站立手臂姿态 | HumanoidModel.createMesh、PlayerModel.createMesh、AnimationUtils.bobModelPart |
| 名牌锚点 | 站立attachment 1.8f + 0.5；不受人物0.9375缩放影响 | EntityAttachment.NAME_TAG、SubmitNodeCollection.submitNameTag |
| 字形比例与朝向 | 0.025f世界单位/字形像素；随观察相机right/up轴面向观察者 | SubmitNodeCollection.submitNameTag |
| 字体 | 26.2 ASCII位图及provider，ascent=7，读取字形alpha宽度计算advance，nearest采样 | font/include/default.json、BitmapProvider、GlyphBitmap.getTop |
| 可见文字 | 站立正常层为不透明白字、无阴影；背景默认黑色alpha63/255；保留see-through层与深度测试正常层 | NameTagFeatureRenderer.prepareText、SubmitNodeCollection.submitNameTag |

`src/lib/vanilla26/profile.ts` 集中保存版本参数；geometry.ts负责网格，font.ts负责字体与世界空间billboard，math.ts负责观察矩阵，gl.ts/scene.ts负责GPU资源及提交。不再保留第二套CSS名牌距离和缩放规则。

预览固定FOV=70°、明亮环境，使用客户端实体方向光参数；没有模拟任意世界的光照贴图、雾、动态天空、受伤、行走、披风或资源包。名字覆盖Java玩家名的ASCII字符，未加载Unicode/unifont完整字库。字节码参数核对不能代替实机图像一致性验收。

## 交互与皮肤链路

左下人物、放大预览和账号正脸头像从Account.skin解析同一皮肤。未设置时使用26.2内置Steve；在线资料尚未同步时明确标识，不依据用户名冒认第三方纹理。点击人物打开预览，账号管理保留独立入口。

水平拖动绕人物360°，竖直拖动改变观察俯仰；方向键、旋转按钮和Home/复位可用。人物直立，名牌留在世界锚点并面向观察者，距离和大小随共同透视变化。可切换帽子及服装外层。侧栏按最新指针位置在下一帧绘制，静置时停止绘制。「减少动态效果」保留鼠标和笔的直接指向反馈。对话框打开时暂停背景跟随，关闭后恢复。WebGL 上下文恢复时重新加载当前皮肤。

| 账号 | 更换入口 | 当前效果 |
| --- | --- | --- |
| 离线 | 皮肤文件夹 + PNG导入 | 原生壳按点击创建/打开`$DATA/YLMCL-rust/skins/offline/<name>`；浏览器提供PNG导入 |
| LittleSkin | 该账号配置站点的/user/closet | 打开对应皮肤站衣柜；登录由该站点完成 |
| 微软正版 | Minecraft官方Java皮肤资料页 | 打开官方皮肤设置 |

账号列表各自显示正脸及帽层头像，提供独立更换按钮；更改非当前账号皮肤不会激活它。目标依据 [Minecraft官方资料页](https://www.minecraft.net/msaprofile/mygames/editskin) 和 [LittleSkin衣柜](https://littleskin.cn/user/closet) 核对。

本地PNG最大256KB，先检查签名和64×64/64×32尺寸；旧皮肤镜像补足肢体并清除不存在的衣服层，基础层按不透明规则规范化，外层保留透明。保存为该账号的前端mock数据，写入失败保持旧状态；本地预览不等于上传或应用到游戏。

## 接口与验证边界

PlayerSkin/updateAccountSkin是UI内部模型与mock动作，未注册业务Tauri command。真实账号授权、纹理缓存刷新、披风与游戏内应用均未连接。W-015的后端契约记录已存在，本轮仍保持用户要求的mock工作范围。

目录/网站跳转使用官方 [Tauri Opener](https://v2.tauri.app/plugin/opener/) 与 [File System](https://v2.tauri.app/plugin/file-system/) 插件。权限限定皮肤子目录的mkdir/open-path及官方皮肤页/HTTPS衣柜URL；无删除、任意读写或进程执行权限。原生壳尚未完整编译及系统文件夹实机验收。

原生检查：离线缺tauri依赖，联网索引更新未完成后中止；独立访问tauri索引地址10秒超时（curl exit28）。环境检查发现MSVC/WebView2/Rust可用，Rust格式检查exit0；这不代表原生编译已通过。

`pnpm test`：36 passed / 0 failed / 0 skipped，含账号隔离、保存原子性、输入验证、三维锚点、侧面/背面/俯视billboard及模型高度。`pnpm run build`执行严格类型检查和生产构建。`/tests/vanilla26.html`显示六种固定观察角度；它提供复现入口，不冒充Minecraft原版基准截图。
