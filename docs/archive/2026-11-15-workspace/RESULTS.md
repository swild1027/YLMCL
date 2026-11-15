# 本轮治理与清理结果

2026-11-15；本轮只变更治理、文档与维护工具，不改产品代码，不接收Java候选到main。

- 固定四角色/多CURRENT/消息与认领机退出当前工作面；主控协议仅AGENTS，唯一交接在主仓agents/CURRENT.md。
- 旧规则、长日志、历史计划和根树工作副本按manifest归档，原始未提交输入及Git bundle保留于主仓target/governance-preserved。旧编号和原始历史不重写。
- 可再生缓存已删除 28838780138 字节；保留所有相邻实例、世界、运行副本和证据。
- 非强制退休 37 棵checkout，保留全部分支引用与所有分支bundle。ignored非缓存材料移至target/retired-worktrees/<树名>/，原始补丁在governance-preserved/worktrees/<树名>/。
- 5棵留存树原规则已改为主仓入口指引；独立未交材料未改写或删除，原治理文件有快照。它们不是在途子任务或活动交接。
- 13项维护工具回归通过，包含主树分支变化时仍读主仓CURRENT、邻接证据保留及junction拒绝。旧清理器删除邻接模拟证据的负例见FAILURES F16。

## 退休树与保留的提交

| checkout | HEAD |
| --- | --- |
| ylmcl-context-cleanup | `b8bc11ea69480f32beadd623be4644d5b2c04d6f` |
| ylmcl-dispatch-rule | `d7001187a96e7964a4b2e882dbfea4dc8b6d982a` |
| ylmcl-download-pack-dispatch | `f5d7db757a9b891d79529e1be8fb31f6891339e4` |
| ylmcl-engine-backend | `1d52bc02006743dcd38f6843ecad14be91c1b00f` |
| ylmcl-engine-quality | `1d52bc02006743dcd38f6843ecad14be91c1b00f` |
| ylmcl-leader-greenfield-simplify | `66c6bf4cf70137c0b57391cf16ed1d7b78cc7fe9` |
| ylmcl-leader-m0-fabric-boundary | `df8f11f500acb9078a16378d8db7768f677283ea` |
| ylmcl-m5-2b-dispatch | `42c8c5e67670d28e716665445b81de32a2d6e5c8` |
| ylmcl-m5-dispatch | `fd7d0f0da2c5746c3b800fb81e3e976ce23eaa64` |
| ylmcl-m5-first-review | `593eed1e00acacbf24b705d54f73c1d2b88a1de3` |
| ylmcl-native-product | `6d84ff9f021689550ce163f2d5d6e633aacc549d` |
| ylmcl-player-flow-plan | `7c69355337bba770db4f8ba5a3b5537b95ff1643` |
| ylmcl-ds-download-pack | `a1a5079d4c81ad2a2d2c02e9721415a20617a6a7` |
| ylmcl-ds-littleskin-wiring | `604142051a6624dea1a4cf2445915928da54fd78` |
| ylmcl-ds-local-versions | `08acffc314b38313b190d4e71a9a35e6432d7725` |
| ylmcl-ds-m5-1 | `f3f246f8129ba408e5c59edca191d1579982edbe` |
| ylmcl-ds-m5-2a | `25181aca2c8ffba3c4790fa1c0844a697e0c659f` |
| ylmcl-ds-m5-2b-quality | `19d6cf06cd2b741de25c628b72891677e6606639` |
| ylmcl-ds-m5-2b1 | `c541132fb1c097e53aa639462bb6b06a2fac729f` |
| ylmcl-ds-pack-auth | `bc5765797732adf1c5e01c01a1e1bbc5f8065647` |
| ylmcl-ds-w6-compat | `fb108e414ec039b53cd5be0ea018d70dafd2b5c6` |
| ylmcl-ds-w6-download-fix | `287c3bd4d834ef6bd4fdb36aa21b69c3930b9829` |
| ylmcl-engine-frontend | `8ee8015c7e1c55080b66ba165f82397bad108984` |
| ylmcl-gpt-download-center | `a4dd345648bfffa0963da8cd8cf1987929a11af6` |
| ylmcl-gpt-download-pack | `fc2cc7510c69c23d4e7e849d619972ee733b7b14` |
| ylmcl-gpt-launcher-pain-research | `062f713864b4cf1a96d96431bbd708df578358de` |
| ylmcl-gpt-littleskin-ui | `7e0818163899fe4cb31a338cdf6b2165a317e0b8` |
| ylmcl-gpt-local-versions | `9c3801249063373d441f7e4a7bc393c1857981ef` |
| ylmcl-gpt-m5-contract-consume | `0c0072f908675021e5b14c9f2192cdd503f5122a` |
| ylmcl-gpt-m5-copy-fix | `06bf451468954d012ac1ef7d360826ccbc4cb29f` |
| ylmcl-gpt-m5-native-check | `c425a0b6db6b868d7ffc3a5c9a1ae34097846c46` |
| ylmcl-gpt-w6-second | `159de9b24fbda7f6a081548718edfe0d1a3457e4` |
| ylmcl-gpt-w6-verify | `08c63b96049e5c317741cbba22e60aa872adbef0` |
| ylmcl-leader-local-versions | `af596ac522c120750581f09acbe63276714c3f35` |
| ylmcl-local-versions-integration | `0380922d1800323718ec8366327fd5303dcbde3e` |
| ylmcl-review-local-versions | `65a40613f647331f1291f336dd7417e353340123` |
| ylmcl-w6-coordination | `1826f71d935f3daf1a98c0726d5bb25b1fc70cf9` |

## 留存树

| checkout | 原因 |
| --- | --- |
| ylmcl-ds-review-w6 | outside primary workspace |
| ylmcl-gpt-m5-0 | outside primary workspace |
| ylmcl-gpt-pack-auth | source/untracked changes outside legacy records |
| ylmcl-pre-v0-1-0-main | source/untracked changes outside legacy records |
| ylmcl-v0-1-0-integration | source/untracked changes outside legacy records |

## 恢复入口

提交由原本地分支和all-branches.bundle保留；需要恢复时先核对树名/HEAD，再从明确引用创建新树，将changes.patch与原始文件按快照恢复。保留区中的数据不因不在活动树中而变成垃圾。完整路径及逐项移动记录只留本机，避免个人信息进Git。
