# 多源下载目录与制品存储

## 导航与能力

> 以下记录保留最初的目录接入边界。后来启用的下载安装链和当前入口见[在线整合包安装](CATALOG-PACK-INSTALL.md)。客户端目录已撤下不属于客户端完整安装链的插件入口；百科关联不变。
> 当前的多选、融合、合卡、取消与预取策略见[流式联邦搜索](STREAMING-FEDERATED-SEARCH.md)；下文关于“未实现排序融合或合卡”是当时的边界。

用户先选资源类别，再在该类别里选来源。GPUI 下载中心「整合包」包含 Modrinth、CurseForge、FTB、Technic、ATLauncher、GTNH 官方；「服务端插件」包含 Hangar 与 SpigotMC。项目详情显示实际数据发布方，外链只会在用户点击后打开。MC 百科不是下载来源，也不是自动解析或匹配外部文件的依据。

| 来源 | 搜索与版本资料 | 实际交付 |
| --- | --- | --- |
| Modrinth / CurseForge | 原有搜索、版本和兼容性逻辑 | 保留原有托管安装和任务 |
| [Hangar](https://hangar.papermc.io/api-docs) | 官方案例的公众项目列表，列出托管版本和平台 | 重新从版本 API 绑定文件名、字节数与 SHA-256；仅限 Hangar 托管 JAR。保存到用户选的文件夹，不在这里装服 |
| [FTB](https://www.feed-the-beast.com/blog/p/ftb-api) | 官方第三方 API，搜索 ID 后有界并行取名称与版本；版本保留独立 ID | 选择具体版本保存官方 JSON 清单；不是安装完整包。不自行补齐受限的第三方下载 |
| [Technic](https://github.com/TechnicPack/LauncherV3/blob/master/src/main/java/net/technicpack/platform/http/HttpPlatformSearchApi.java) | 使用公开开发客户端查询协议；不伪称能证明任意整合包的游戏或加载器版本 | 打开对应的 Technic 项目；未自动执行文章、Solder 外部 URL 或安装器 |
| [ATLauncher](https://wiki.atlauncher.com/api-docs/v2/query-examples/public/) | 公开 v2 GraphQL，变量式查询与明确的软件 User-Agent；使用发布方的 latestVersion | 打开对应的 ATLauncher 项目，未自动安装 |
| [Spiget](https://github.com/SpiGetOrg/Spiget) → [SpigotMC](https://www.spigotmc.org/wiki/resources/) | 第三方索引，保留已测试版本、付费和外链标记 | 只打开 SpigotMC 详情；不把付费、外链和托管文件当成同一个下载协议 |
| [GTNH 官方](https://www.gtnewhorizons.com/version-history/) | 专项条目、真实版本历史；严格匹配官方主机、客户端 ZIP 路径、版本和 Java 变体 | 保存选定的 Prism / MultiMC ZIP；没有发布方摘要时只计算本地指纹；未进行真实整合包导入或 JVM 启动 |
| [MC 百科](https://www.mcmod.cn/modpack/00001.html) | 延用已核对的项目映射，补充 GTNH 对应词条 | 详情跳转，不抓正文、不用名称相似度冒充已匹配 |

## 结构与边界

```text
官方目录 / 第三方索引
  → 有能力声明的 Provider Adapter、请求和响应校验
  → 目录会话索引：发行身份、已证实的同一作品、各来源游标
  → 下载中心：结果列表、来源详情、选择具体版本
  → 已有下载任务 → 校验与分型指纹 → 已有内容寻址缓存 → 保存副本
```

- **Federated Search：**一条搜索在适用的 adapter 上独立执行，复用目录滚动会话的取消、异步提交、续页和预算。不同来源的下载量／排名不直接比较。可参阅 [RRF](https://www.elastic.co/docs/reference/elasticsearch/rest-apis/reciprocal-rank-fusion)：如果未来要全局排序，可对稳定首屏候选融合；本实现优先保住已经显示的行，不因慢源收到结果而重排。
- **Entity Resolution：**发行身份保持 `provider + remote_id`。GTNH 的官方、Technic 与 CurseForge 关系来自 [GTNH 上游 README](https://github.com/GTNewHorizons/GT-New-Horizons-Modpack/blob/master/README.md)与 [CurseForge 项目 ID](https://www.curseforge.com/minecraft/modpacks/gt-new-horizons/files/all)，只作为详情页可核验的关联，保留每个发行源的独立卡片、版本与详情。不在本次实现跨源合卡、匹配算法或排序融合。索引是有界会话状态，不是全球扫描或跨会话数据库。
- **Metadata Enrichment / Provenance：**百科、语言别名、Java 变体等只补可阅读信息。未知游戏兼容性不通过硬筛选。目录元数据（例如 Spiget）不能授权文件下载。手工 SHA-1、Hangar 声明的 SHA-256 和本地计算的指纹区分显示；官方入口、发行身份和文件路径不互相冒充。
- **CAS：**复用已有的 [DownloadManager 缓存、租约和校验](../../crates/ylmcl-download/src/cache.rs)。Hangar 验证发布方 SHA-256 后再复用现有 canonical blob；GTNH ZIP 和 FTB 清单在选定下载后可按本地摘要入库。未取得发布方摘要时，内容地址只表示“这些是相同字节”，不表示发布方签名。缓存使用现有配置和回收，不建立第二个缓存，也不从源列表后台下载制品。

## 验证

`catalog_provider::tests` 覆盖规范化、同名隔离、GTNH Java 变体、Hangar 托管/外链/缺失摘要；显式的 public smoke 只请求元数据，核对六个索引入口以及 Hangar、FTB 和 GTNH 的版本资料。目录会话测试覆盖关联不合卡、不重排已发布发行源，下载缓存测试覆盖同摘要复用和拒绝错配。本记录不声称老 WebView 已接入、FTB 受限文件可完整安装，或实际下载过公开大型整合包。
