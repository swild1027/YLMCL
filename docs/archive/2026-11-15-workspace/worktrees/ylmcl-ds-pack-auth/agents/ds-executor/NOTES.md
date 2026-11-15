# ds-executor 近期表达

历史原文已[归档](../../docs/archive/journals/2026-11-05-main-ds-executor-NOTES.md)。当前任务先看 [ROADMAP](../../docs/ROADMAP.md#9-当前调度与交付接点) 与本地CURRENT；归档结论绑定当时SHA。新表达从此向下追加，不回填过去状态。


## W-156 · 2026-11-08 21:45 · pack-auth 本地 CurseForge ZIP 辅助回归

- 表达类型：验证、测试。
- 主题与状态：pack-auth-local-zip-regression；needs_review。
- 内容：最小 CurseForge 客户端 ZIP（MC 1.20.1 + forge 47.4.0，files=[]）经 CLI instance import 成功：exit 0，source.adapter=curseforge-pack-v1，managed_files=0，overrides=1，installed=false，overrides/config/example.txt 按用户数据写入；registry 仅 1 个实例。无清单 ZIP exit 2，invalid_argument 提示缺少 Modrinth/CurseForge 清单，失败后 registry 仍仅 1 个实例。
- 工程影响：提供可复现的最小本地客户端 ZIP 输入与 CLI 行为证据，不影响产品实现。
- 依据：fixtures/pack-auth/README.md；curseforge-minimal.zip sha256 a39faaa8…；no-manifest.zip sha256 568ce338…；CLI import exit 0 / exit 2 输出；提交 bc5765797732adf1c5e01c01a1e1bbc5f8065647。
- 工作范围：fixtures/。
- 后续计划：leader 按 bc57657 接收 fixtures；有 key 环境补公开包依赖解析；如需端到端再排安装/启动/GUI。
- 未决或分歧：在线必需依赖解析（需 YLMCL_CURSEFORGE_API_KEY）、install job、Forge installer、启动/进世界与 GUI 导入未验；直接 target 构建受宿主 proc-macro2 probe 清理锁影响，改用临时 CARGO_TARGET_DIR。
