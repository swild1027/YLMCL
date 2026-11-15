# 目录服务与2A消费组合核查

日期：2026-11-06；leader。源码输入：后端738fc27/c541132、前端0c0072f、质量19d6cf0。组合代码191a7f09bf1008ba7754e93e2c101dfb785b9115。

## 裁定与进度

后端已实现AppService game_catalog/component_catalog与CLI，公开命令名list_game_catalog/query_component_catalog；前端仅交2A镜像、映射及显式preview样本，未接native目录。质量探针绑定旧4b19b17，只是准备工作，不能算已审新代码。上一轮主控确认小SHA的等待造成了实际接合停顿，现按用户授权取消该小门禁。

**本轮组合未通过，不作可交付产品接收。** 已提交基础完整保留并作为连续包M0的调试输入；不退回独立重派一轮，原owner与ds-reviewer在包内闭合下列问题后自动继续。

## 必须由包内M0闭合的问题

1. 前端P1：合并后pnpm test为98通过/3失败（共101）。新增catalog_unavailable/catalog_response_invalid进入共享fixture.errors，但frontend/src/lib/acquisition.ts的FailureReason及oneOf仍是原15项，parseAcquisitionSamples在:389拒绝整份样本；preview样本页加载也会抛错。定向探针确认仅移除这两种新reason的测试副本后旧形状可消费，原fixture未改动。前端owner接收后端新形状并补消费/错误回归，不删除样本或放宽为任意字符串。
2. 后端P2：app/catalog.rs约:320按“有真实发行且有adapter/install_path”返回Supported；contract/acquisition.rs的Supported仍要求该版本/组合全流程有证据。frontend标签与可选判据使用此字段，所以255个发行版本会被当成已支持，note免责声明无法修复结构化语义。后端统一发现、可安装能力与全流程证据，前端同时消费，保持旧wire兼容与未知保守默认。
3. 后端P2：fabric_component遍历metadata_candidates时，首个候选404、空数组、403/429、坏JSON直接return。mirror_first且镜像未同步而官方有发行时会错误报告无发行/受限且不查下一候选。按已允许策略核对其他候选、保留各源诊断，only-official和官方真实受限语义保持；加镜像滞后/失败与官方成功的定向回归。

## 本轮主控实际检查

- 组合树运行cargo test -p ylmcl-contract -p ylmcl-app -p ylmcl-cli --offline --locked -- --test-threads=1：**333通过/0失败/0忽略**，14组，exit0。仅受影响Rust范围；实施者全workspace616/0/1为来源证据，不充作本轮统计。
- 组合pnpm test：**98通过/3失败**，exit1；失败全部为acquisition样本解析。target/probe-consumer-drift.ts只读探针独立定位新错误reason，未改生产/fixture/断言。
- pnpm build、pnpm build:native串行通过，native的AcquisitionSample chunk不存在；这不改变组合测试98/3的红灯裁定。真实Tauri窗口、公网、游戏未复验；不以CLI来源快照或受控HTTP代替前后端接线。
- owner记录的真实公网目录成功与12项受控来源/4项CLI验证保留来源c541132；本轮未独立复现公网。19d6cf0探针/报告已接入，需质量按新SHA扩展后重验，不能只跑旧字符串计数就宣称新目录通过。

当前进度与任务在[ROADMAP](ROADMAP.md)，连续包边界在[DOWNLOAD-PACK](DOWNLOAD-PACK.md)。本报告绑定上述输入；修补后的结论由质量记录新SHA，不回写本次红灯为绿灯。
