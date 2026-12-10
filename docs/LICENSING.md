# 当前许可与历史许可

当前 YLMCL 自有代码只按 [GPL-3.0-only](../LICENSE) 提供。根许可正文是 [GNU GPL 第 3 版官方文本](https://www.gnu.org/licenses/gpl-3.0.txt)，项目声明明确选择第 3 版，而非正文附录中示例的“or later”。

自有代码此前按 Apache-2.0 发布，已授予的权利不受影响；当时的许可原文可用 `git show 52c41b3:LICENSE` 查阅。Git 历史不重写。第三方 Apache-2.0 文本集中于 [LICENSES](../LICENSES/README.md)，它不是当前 YLMCL 自有代码的第二份许可证。

## 核查范围

- 项目权利人确认：YLMCL 自有代码由其独立主导并使用 Codex 辅助开发，没有需要另行协调重新授权的外部独立贡献者。本次按此确认统一有权重新授权的自有代码，不扩展到第三方代码或素材。
- 核对 Windows 锁定工作区的 Cargo 元数据：核心 351 个、GPUI 613 个具有登记来源的包（两个集合有交集）。未见 GPL-2.0-only 或无许可表达式的登记来源包。内置 GPUI 补丁保留上游 Apache-2.0；BSD-3-Clause 的适配器引用保留署名。单用 MPL-2.0 的重点是 `option-ext` 和 `symphonia` 相关 crate；检查其 Rust 源码未发现禁止二级许可证的 Exhibit B 文件声明，仍需按 [Mozilla 对 MPL 组合分发的说明](https://www.mozilla.org/en-US/MPL/2.0/FAQ/)保留相应义务。元数据不替代单文件或扩展构建组合审计。
- 视觉资源、第三方许可、品牌和账号服务审批不因本迁移改变。没有重新申请正版登录审批，也没有重新发布或调整资源。现有边界见[第三方声明](../THIRD-PARTY.md)。

发布安装包或其他二进制前，仍需按实际已启用特性、内嵌代码及随附文件核查对应源码、构建脚本、版权声明与许可证的递送。本次不是二进制发布或完整法律界面建设。
