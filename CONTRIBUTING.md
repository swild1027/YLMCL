# 参与开发

从[开发与验证](docs/DEVELOPMENT.md)找到本次改动对应的命令。跨入口修改先用[接口索引](docs/INTERFACES.md)定位 Rust 所有者与消费者。仓库维护与审查分工见[工程协议](AGENTS.md)。

## 本地提交

在实施的工作树运行 `git status --short`，核对归属后按路径或补丁暂存。下列命令中的路径替换为本次文件。

```powershell
git add -- <paths>
git diff --cached
node scripts/git-doctor.mjs --check --staged
```

最后一条命令已包含 `git diff --cached --check`。集成候选时，按实际提交 SHA 检查差异和验证范围。PR 说明触发场景、行为变化、已运行的验证和剩余限制。涉及持久化、取消或恢复时，附相应失败路径的结果。

YLMCL 当前自有代码只采用 [GPL-3.0-only](LICENSE)，不是“第 3 版或更高版本”。提交原创改动时请确保你有权按此许可证贡献代码；引入第三方代码、素材或夹具时，保留原授权与署名，记录来源并核对其再分发权限。见[第三方声明](THIRD-PARTY.md)与 [fixtures 来源](fixtures/README.md)。

请勿提交真实账号、保存文件、诊断转储、签名材料或从游戏与第三方服务下载的整包。复现优先用合成夹具；必须依赖外部材料时，单列来源、摘要及可公开的依据。涉及隐私、存档安全或凭证的问题按[安全说明](SECURITY.md)提交，不要直接贴原始日志。
