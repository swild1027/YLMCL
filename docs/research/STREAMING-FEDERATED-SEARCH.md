# 下载中心：流式联邦搜索

## 选择与能力

玩家按资源类型保存来源，服主分别保存建服整合包、服务端插件、模组和数据包的来源。可清空、全选或任意组合；全选跟随当前能力，明确选过的集合在切换类别或加载器时不会被改写。不支持当前类型/加载器的来源不展示也不请求。旧的「默认资源来源」仅作为没有单独保存过的玩家类别的默认值。

能力由 Provider 层决定。Hangar 只进入 Paper 插件查询；SpigotMC 条目仍是项目页跳转。建服整合包保留 Modrinth/CurseForge 的既有服务端交付合同，不把客户端整合包的下载支持当成建服支持。

## 输出与资源预算

- 仍然是一个会话、一个虚拟列表；每个来源各有分页位置、错误、重试、滚动延迟估计和取消句柄。Provider 自己决定固定页长和上游结果窗口。图片、下载/安装任务与搜索网络链路没有绑定。
- 单源直接按上游次序落行。无关键词的多源浏览，用平滑加权轮询（SWRR）交错当前就绪的来源；关键词查询，有两路以上候选同时就绪时，以各来源自己的原生排名做有界加权 RRF。可直接交付的来源权重略高于索引跳转来源；权重不来自平台下载量。
- 有待融合结果时，首个响应最多额外等 65 ms，其他来源先回来即可提前提交；只剩一路就绪时直接输出，不等超时的来源填坑。类比 [Elastic 的 RRF 候选窗口](https://www.elastic.co/docs/reference/elasticsearch/rest-apis/reciprocal-rank-fusion)和 [NGINX 的 SWRR](https://github.com/nginx/nginx/blob/master/src/http/ngx_http_upstream_round_robin.c)，不直接把服务端批量检索实现搬进桌面。按 [Solr 对有序流 merge 的条件](https://solr.apache.org/guide/solr/latest/query-guide/stream-decorator-reference.html#merge)，当前异构平台没有共同的单调排序键，不做假装全局有序的 K-way Merge。
- 窗口提交后只向尾部增加，已看见的行、选中项目和返回锚点不重排。每源至多一个在途页；候选缓冲超过 8 条暂停该源续页，单次请求最多 24 条（固定页由 adapter 决定且目前不超过 20）。全局上限继续使用 16,384 条发行记录 / 约 12 MiB 元数据估算，并沿用滚动速度和 RTT 决定预取时机。不为追求融合分数收集全源全量结果。
- 停止搜索取消该会话的请求，保留已有结果；新查询和换来源会作废旧代次，网络回包和融合计时器都不能发布到新会话。玩家历史访问暂离时只停止新预取、解除该视窗的封面需求；已发出的页可以收进原访问，不写进另一个访问，返回也不用重发。服主目录离页仍暂停其读取。

## 同一作品与独立发行

只有已核对的上游来源身份才可以跨源合卡：GTNH 使用[项目上游](https://github.com/GTNewHorizons/GT-New-Horizons-Modpack/blob/master/README.md)核对的发行，ViaVersion 使用[作者列出的分发渠道](https://viaversion.com/downloads.html)以及[其 SpigotMC 发布页](https://www.spigotmc.org/resources/viaversion.19254/)；另包含常见客户端模组 [Sodium](https://www.curseforge.com/minecraft/mc-mods/sodium) 与 [Iris](https://irisshaders.dev/download/) 的正式发行映射。首次输出固定代表行，后续发行并入其详情入口，不替换代表行；RRF 在尚未提交的窗口可利用多路命中。合的是结果呈现，不是文件、版本、签名或安装权限。未知关系及同名项目分别显示，不发逐条补全请求或维护猜测性的全局作品库。

## 验证

- 会话和偏好测试覆盖单源顺序、快慢源隔离、已提交前缀、合卡、同名隔离、每源页长、缓冲上限、取消与旧代次、本地保存和跨类别隔离。
- [原生搜索回放](../../scripts/gpui/federated-catalog-replay.mjs)使用回环 Modrinth 和内置 GTNH 目录，验证任意组合、清空、类型切换、重开和延迟响应不能越过取消。服主已有下载中心控件用无头集成测试验证插件与模组能力切换，不启动签名管理器。
- [滚动回放](../../scripts/gpui/catalog-scroll-replay.mjs)在 980×680 与 1120×760 两种窗口各跨过三个分页边界，未观测到触底等页，详情返回锚点误差为 0。回环结果不代表所有公网来源的延迟。
