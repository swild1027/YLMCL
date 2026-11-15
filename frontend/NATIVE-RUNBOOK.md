# 原生构建与验收入口

当前命令与Windows完整性检查统一见[开发验证](../docs/DEVELOPMENT.md)，实际候选见主仓[CURRENT](../agents/CURRENT.md)。旧R19/R20、MSVC、TEMP和覆盖层排查均已[归档](../docs/archive/2026-11-15-workspace/candidate/frontend/NATIVE-RUNBOOK.md)，不是本轮环境前提。

preview/native是构建时选择；原生业务通过Tauri→AppService，IPC失败不回退mock。内嵌前端产物和依赖Vite的开发壳分别验证。真实窗口、下载安装、游戏内部状态分别记录，浏览器替身不代替原生证据。
