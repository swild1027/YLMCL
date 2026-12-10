# 默认预览皮肤与字形

- 随包皮肤均为 YLMCL 独立生成的原创像素美术，不含 Mojang 皮肤或其改色。64×64 皮肤布局、经典／纤细两种模型和按玩家 UUID 选择的 18 个预览槽位不变。路径中的旧名只为兼容已有前端配置及资源引用，不表示官方角色肖像。玩家导入的 PNG、账号端取得的皮肤和游戏本体素材不受此替换影响。
- 预览名牌使用 [Daniel Hepper 的 font8x8 基本拉丁字形](https://github.com/dhepper/font8x8/blob/8e279d2d864e79128e96188a6b9526cfa3fbfef9/font8x8_basic.h)，上游标明 Public Domain。原始头文件及署名保留在 `scripts/public-assets/`。生成后的字形表不是 Mojang 客户端的位图或 provider 文件。
- `26.2/evidence.json` 记录了公开可描述的渲染观察、参考版本和接口位置；不是游戏资源。生成方法和 SHA-256 见[素材说明](../../../scripts/public-assets/README.md)。构建时不下载官方皮肤，不依赖游戏安装。
