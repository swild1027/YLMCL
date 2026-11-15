# 开发与验证

接手读[AGENTS](../AGENTS.md)和主仓唯一[CURRENT](../agents/CURRENT.md)。历史环境、统计及验收记录在[档案](archive/2026-11-15-workspace/README.md)；已证实反例在[FAILURES](../agents/FAILURES.md)。

## 构建

依赖版本以锁文件为准。Windows原生需要Rust MSVC、C++ Build Tools/Windows SDK及WebView2；前端Node版本和包管理器见`frontend/package.json`。没有缓存时正常联网安装，有缓存时可加`--offline`，保留`--locked`/`--frozen-lockfile`。

仓库根：

```powershell
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
```

前端：

```powershell
cd frontend
pnpm install --frozen-lockfile
pnpm test
pnpm run build:native
pnpm native:build
```

根7个crate不包括独立Tauri；需要时另外执行`cargo test --manifest-path frontend/src-tauri/Cargo.toml --locked --lib`。临时验证`custom-protocol`时先构建native前端，再构建内嵌资产的壳，记录实际编译选项；普通debug默认devUrl，不能将它当脱离Vite可运行的产物。

## Windows原生验收

先读与任务有关的失败记录。源工作区可能带Low标签，必须检查确切exe和实际进程令牌；父PowerShell权限不是子进程证据。当前工具`scripts/stage-native.ps1`可创建同字节普通用户副本并核对SHA，`scripts/windows-integrity.cs`可读标签/进程RID。它们不提权、不改变源ACL，也不代替真实窗口业务验证。

```powershell
pwsh -File scripts/stage-native.ps1 -SourceExe '本次构建的确切exe绝对路径'
```

按输出路径验证实际进程与前端来源，验收数据/profile独立于真实实例。游戏窗口由用户手动操作的约定继续有效。不为了测试成功关闭用户覆盖层或更改系统安全设置。

## 检查与清理

`node scripts/check.mjs --scope repository|rust|frontend|native|all`是显式检查入口，`--plan`只列命令。只跑受影响部分。文档检查覆盖当前导航和档案摘要，不执行旧协调工具。

`node scripts/workspace-hygiene.mjs`默认只读。实际清理遵循AGENTS的数据/路径边界；不能将target整体当缓存。Windows删除/移动先验证绝对路径和reparsepoint，保留未交成果、实例、世界和证据。自定义Cargo target只删除其中已识别debug/release等构建目录，不能连同邻接验收材料一起删除。

Git操作见[GIT-WORKFLOW](GIT-WORKFLOW.md)，产品边界见[ARCHITECTURE](ARCHITECTURE.md)、[INTERFACES](INTERFACES.md)、[COMPATIBILITY](COMPATIBILITY.md)。
