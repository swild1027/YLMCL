# 公开发布检查

这是源码和工程基线的发布清单，不是对当前仓库或历史的再分发授权。第一次公开前分别审查**要公开的提交树、每个准备公开引用的全部祖先、发行附件**。源码归档和 Git 推送不同；文件从最新提交删除、加入 `.gitignore` 或设置 `export-ignore`，都不会改变祖先中的对象。

## 第三方材料

| 材料 | 目前可核对的来源 | 发布门禁 |
| --- | --- | --- |
| GPUI 两处本地补丁 | [gpui-pre](../desktop-gpui/vendor/gpui-pre/YLMCL-PATCH.md)、[gpui-pre-windows](../desktop-gpui/vendor/gpui-pre-windows/YLMCL-NOTES.md)，以锁定的 crates.io 版本为基线 | 两个上游归档摘要均已核对；保留 Apache-2.0 和上游归属，逐文件标明 YLMCL 修改。二进制包也要核对署名与许可文本。 |
| 旧 Forge 回归探针 | [源码与 Advanced Backups 引用](../server-adapters/forge-1.20.1/README.md)，仓内有 BSD-3-Clause 文本 | 构建产物不跟踪；源码归属及涉及历史 JAR 的分发分别检查。 |
| 通用 JVM 捕获组件与 D3D 着色器 | [Java 构建配方](../server-adapters/jvm/README.md)，HLSL 源码和运行时使用的编译输入同树 | 通用捕获 JAR 用 javac 17.0.21.1 重建后与仓内文件逐字节一致；着色器仍需独立复建核验。两者都是构建依赖，不是成套游戏或第三方整合包。 |
| 默认封面、皮肤、字形、背景及图标 | [原创生成器及来源](../scripts/public-assets/README.md)与 public-domain font8x8 | 不随包分发原始 Mojang 资源、第三方加载器图标或 Java 品牌图；原游戏及玩家自行使用的素材仍由其各自权利人管理。 |
| 测试整合包及版本元数据 | [夹具说明](../fixtures/README.md)、[锁定的 M4 来源](../fixtures/m4/sources.json) | 真实外部测试包走下载和摘要校验，不随源码出货。小型合成 ZIP 和包夹具保留；引用的第三方版本元数据单独核对，不因文件小而默认授权。 |
| Rust / npm 依赖 | 根 Cargo 和 GPUI 锁文件；Tauri 与前端锁文件只作为退役记录。Rust 源头门禁在 CI 执行，锁定解析可用于按目标列清单 | 发布二进制前读实际许可文件并生成随包告知；注意 MPL-2.0（含 Symphonia、option-ext 等）等表达式的条件。软件包的许可信息不会给图像、模组或玩家数据授予权利。 |

[素材对标与边界](ARTWORK-PROVENANCE.md)区分少量识别性界面素材、游戏原始资产、第三方原创图形与品牌。Minecraft 的品牌与内容应对照 [Minecraft EULA](https://www.minecraft.net/en-us/eula) 和 [Usage Guidelines](https://www.minecraft.net/en-us/usage-guidelines)。当前 [GPL-3.0-only](../LICENSE) 不替代[第三方授权](../THIRD-PARTY.md)；历史许可、已核查范围和二进制发行义务见[许可记录](LICENSING.md)。

## 推送前逐项核准

1. 确定候选 SHA、公开分支、标签以及准备保留的祖先。不要镜像推送本地协作、预览、归档或工具内部引用；不要复制现有工作区的 `.git` 到发布目录。
2. 本地扫描选定引用的全部可达历史；检查作者和提交者身份、绝对路径、归档内成员与截图。凭证疑似命中时先核实；真实泄漏按 [GitHub 指南](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/removing-sensitive-data-from-a-repository)撤销或轮换，不把凭证写进报告。
3. 执行 `node scripts/check-public-tree.mjs HEAD`，检查常见危险路径及大对象。这个检查故意只覆盖**提交树**，不是凭证扫描、历史检查或授权证明。
4. 核对上表每一类的公开权利，确认需要保留的归属和素材来源，再用[开发说明](DEVELOPMENT.md)在干净检出运行锁定构建与测试。源码、测试工件、带签名的发行件分别验收。
5. 仓库所有者确认许可证（或仅公开源码供阅读）、历史与提交身份策略、公开仓库位置、安全报告入口和分支保护。首次实际推送、GitHub 可见性及发布附件是另外的操作。

依赖公告门禁应区分已知漏洞、停止维护和撤回版本。首次准备时已按公告更新受影响的 SQLite、serde_json、url 及 Tauri 的 cookie；复扫仍有 GPUI 的 chrono 维护状态提示及个别锁定版本被撤回的提示。已通过依赖来源检查，不等于已认证无安全风险，也不替代实际发行产物的再核查。

## 公开之后如何继续开发

以公开 `main` 作为日常开发祖先，内部原仓及旧分支只作查源和取证。需要引入旧工作时，在公开树的分支中逐项重放已审查的差分，再检查新增对象；不要把内部引用加进来后整分支合并或镜像推送。CI 用完整检出验证[获准的历史根](../scripts/public-history-roots.json)，组合树检查及素材指纹防止回流。历史根校验不替代对重放补丁的凭据、隐私或许可审查。

历史保留提交拓扑和贡献者分组。用于恢复旧 SHA、原作者核对及实验对照的映射留在内部，不随公开树或发行附件发布。旧截图、工件和真实上游样本可能在历史文档中被描述但未随历史分发；最终构建使用当前发布说明，而不是假定每个历史提交都可原样重建。
