# M5第一批交付验收

日期：2026-11-05；leader。共同输入4a44d9f；后端54b383ee150543ecfca2ded9d6aedff0b935c97e，前端968acac706ab8b628da5da1ccc2cb7142cf69cbc。静态审查；本轮未复跑构建/测试或操作窗口。实施者报告分别为Rust588/0/1与前端97项通过，不能代替下列行为核对。

## 裁定

两份已提交成果保留，暂缓整体接收/契约正式冻结。后端有加法DTO、动态组件ID、分页/具体文件/目标与既有job引用；前端有统一导航、旧路由和实例上下文结构。这些是本次范围内的有效基础，尚未接通真实获取。

## 接收前修补

1. **前端 P1：已有原生新建能力被占位流程替换。** NativeWorkspace.tsx移除NativeCreateDialog及其渲染，App首页和实例创建均转download/game；DownloadCenter.tsx:150及:198附近版本/组件选择和下载按钮全部disabled。全树只有未使用的NativeCreateDialog定义，没有其他native创建入口。空实例用户无法再创建并安装原版，只剩整合包导入。导航切片不能在2B尚未交付时中断原有能力。修补归gpt-executor：中心内临时复用现有真实创建/安装入口或保留可到达的明确后备，待新流程可用再替换；不要为此另造安装状态机。回归要覆盖native空实例用户的可达操作，不能只测hash函数。
2. **后端 P2：冲突预览仍可被判为可提交。** contract/src/acquisition.rs:510的is_submittable仅检查Ready及files非空；conflicts可非空，validate也不拒绝这种组合。因此带依赖/组件冲突的预览只要status为Ready仍返回true，后续消费者会得到相互矛盾的提交判据。修补归ds-executor：在唯一后端判据中拒绝未解决冲突，必要时拒绝矛盾形状；增加Ready+非空conflicts与正常无冲突的回归。2B提交时仍需重求并核验fingerprint，不能把此纯函数当真实提交校验。

## 接点与下一步

- ds-executor只修上述契约判据并交追加SHA，先不推进2B；保留原样例语义与旧wire。
- gpt-executor只修已有原生能力回归并交追加SHA；2A样本可先阅读，真实消费等leader确认冻结后接入。
- ds-reviewer复现上述两点并定向回归；不另起实现路线。leader核对修补、组合基线、再裁定冻结和下一包。
- 前端shader/resourcepack/datapack属于展示/路由ID，Rust为shader_pack/resource_pack/data_pack；接入时集中显式映射，不要求路由等于wire，也不把这项尚未接线的差异认成当前bug。
- 两源树非产品dirty均保留：后端LOG/NOTES/本人CURRENT为本轮记录，其他CURRENT为bootstrap快照；前端其余身份CURRENT为bootstrap快照。不代提交。

当前分工只在[ROADMAP §9](ROADMAP.md#9-当前调度与交付接点)维护；本文是绑定上述SHA的审查证据，修补后以新SHA复核，未因计划变化关闭W6真实窗口/公网未验。
