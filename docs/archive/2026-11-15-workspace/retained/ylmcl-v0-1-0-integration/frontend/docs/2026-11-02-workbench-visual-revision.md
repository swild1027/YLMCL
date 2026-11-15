# 橡木工作台与红石视觉返工记录

## 问题证据

实际截图确认初版 CSS 已生效，但仍是普通深色后台：橡木/红石主要靠命名和换色，群系使用抽象缩略图。随后自绘 SVG、横版剪影和简单体素拼贴又分别出现 Terraria 视角、比例失衡、纹理错位、灰度叶片未着色和结构不完整等问题。不能把构建通过当作视觉验收。

## 最终结构与材质

- 首页使用世界地图、启动信息区和底部物品栏，移除最近实例卡片堆叠；启动区不出现“红石控制台”字样。
- 红石使用官方中继器、红石火把和铺设在地面上的 `redstone_dust_dot` / `redstone_dust_line0` / `redstone_dust_line1` 纹理，不用物品栏粉尘图标代替。
- 资源、任务、Java、备份/诊断和弹窗分别使用原版资源图标、红石线路进度、运行装配、维护工作区和物品槽标题，不再保留抽象 `<i>` 图形或只换色的旧面板。
- 整体仍是现代启动器：木质/深板岩材质、细线、克制留白和小面积 MC 彩蛋，不复制整个游戏界面。

## 官方新版资源与模型依据

- 官方 manifest 的 26.2 版本 JSON 来自 `https://piston-meta.mojang.com/v1/packages/ea228cdd1379853393fd73ad0a562c3f5eb7fd9d/26.2.json`。
- 客户端 SHA-1 `2dc72797acbc1b63fc16a11c4ac393605f453754` 与项目既有 `26.2/evidence.json` 一致。
- `public/minecraft/26.2/workbench/` 包含 68 个原始资源；`manifest.json` 记录逐文件来源与 SHA-256。太阳使用新版 `environment/celestial/sun.png`，熔岩/水面只取原始首帧。
- 灰度草地和叶片不直接当最终颜色：着色、透明度和光照属于渲染层，源 PNG 不变。
- 原生模型核对：草方块是单位立方体；仙人掌侧面有 1/16 内缩；海带使用交叉面片；紫颂植物使用细枝与连接结构；红石火把不是粗立方柱。比例由统一世界坐标和模型规则决定，不再手调 SVG 长宽高。

## 渲染与动态

- `voxelWorld.ts` 生成真实单位立方体、选面、模型内缩和交叉面片，并用几何测试固定比例。
- `voxelScene.ts` 复用项目现有 WebGL2 着色器、UV、法线、方向光、透明裁剪与按需 RAF 绘制；没有持续 WebGL 帧循环。
- `voxelScenes.ts` 分别定义森林、樱花、沙丘、雪原、下界、末地、海洋的地形、完整树冠/树干、植物、水体、堡垒、浮岛和原生粒子。
- 环境粒子使用原生贴图和低幅 CSS 运动；减少动态效果时关闭。场景不依赖远程图片、额外三维库或常驻后台渲染。

## 参考样本

- [Complementary Reimagined / Modrinth](https://modrinth.com/shaders/complementary-reimagined)：水面、云层、方向光、反射和层次参考。
- [Complementary Unbound / Modrinth](https://modrinth.com/shaders/complementary-unbound)：更真实的光照、体积感与色彩层次参考。
- [BSL Shaders / Modrinth](https://modrinth.com/shaders/bsl-shaders)：保留原版识别度的植被、水体与光照参考。
- [Redstone mechanics / Minecraft Wiki](https://minecraft.wiki/w/Redstone_mechanics)：红石强度 0–15、粉尘逐格衰减和中继器恢复强度；界面只借用信号线路语言，不伪造业务状态。

参考截图仅保存在本地 `target/vanilla26/reference/` 作为对照，不进入发行资源。

## 验收边界

必须直接检查最终 WebGL 首页、设置图鉴、其他路由、弹窗、浅色/窄窗口和减少动态效果。资源提取、几何测试、前端构建和原生 release 构建都只是回归证据；真实 Microsoft 授权、在线启动、进入世界、CPU 与干净 Windows 发布门仍需同版真机验证。
