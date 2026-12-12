# 第三方声明

YLMCL 自有代码只采用 [GPL-3.0-only](LICENSE)。来自其他权利人的程序、文档、依赖、素材和商标继续适用自己的授权和使用条件。仓库公开不表示本项目为这些材料授予了新的权利。随源码归档的第三方许可见 [LICENSES](LICENSES/README.md)。

| 范围 | 查看来源及现有声明 |
| --- | --- |
| 内置的 GPUI 修改与上游代码 | [集中归档的 Apache-2.0 文本](LICENSES/Apache-2.0.txt)；[gpui-pre](desktop-gpui/vendor/gpui-pre/LICENSE-APACHE)、[gpui-pre-windows](desktop-gpui/vendor/gpui-pre-windows/LICENSE-APACHE)仍保留上游许可证与相邻说明。 |
| 旧 Forge 回归探针的 Advanced Backups 引用 | [适配器来源](server-adapters/forge-1.20.1/README.md)与[含原版权声明的 BSD-3-Clause 文本](LICENSES/AdvancedBackups-BSD-3-Clause.txt)。 |
| 在线取点的 Java 保存观察 | [OW2 ASM 9.9.1](https://central.sonatype.com/artifact/org.ow2.asm/asm/9.9.1)，BSD-3-Clause。构建时移入组件私有命名空间，版权及许可文本随 JAR 的 LICENSE-ASM 和[仓库归档](LICENSES/ASM-BSD-3-Clause.txt)提供。 |
| Rust 与界面依赖 | 对照各工作区的锁文件和实际发行附件的依赖许可。MPL-2.0 等依赖的条款不由根许可证替换；发放二进制时要按实际包含的代码核对对应归属及义务。 |
| Minecraft 皮肤、位图字形，加载器、品牌及封面原图 | `f48b823` 起的原视觉包含第三方材料。来源核对见[素材对照](docs/ARTWORK-PROVENANCE.md)，官方内容与品牌应参照 [Minecraft EULA](https://www.minecraft.net/en-us/eula) 和 [Usage Guidelines](https://www.minecraft.net/en-us/usage-guidelines)；本声明不授予这些材料的独立再分发权。 |
| 测试用外部整合包、安装器和元数据 | [夹具来源](fixtures/README.md)。工程仅按指定摘要准备外部测试输入，不把下载的测试包当作项目自有素材。 |

YLMCL 不隶属于 Mojang 或 Microsoft，也不受其认可或支持。
