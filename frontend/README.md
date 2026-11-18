# YLMCL 桌面前端

在 `frontend/` 运行 `pnpm install --frozen-lockfile` 安装依赖。Node、pnpm 版本及脚本见 [package.json](package.json)。

| 入口 | 用途 |
| --- | --- |
| `pnpm dev` | 浏览器预览，地址为 `http://127.0.0.1:1420`，使用本地演示数据 |
| `pnpm build` 后运行 `pnpm preview` | 查看构建后的静态预览，地址为 `http://127.0.0.1:1421` |
| `pnpm native:dev` | 打开 Tauri 开发窗口，通过 Gateway 调用 Rust AppService |
| `pnpm native:build` | 生成内嵌 native 前端的独立可执行文件 |

原生连接失败时显示错误。账号、实例和任务的真实状态由后端持有。原生数据目录为便携 `data-rust` 或系统 `%APPDATA%\YLMCL-rust`。

按改动查阅[检查命令及 Windows 验收](../docs/DEVELOPMENT.md)、[接口所有者](../docs/INTERFACES.md)、[交互与视觉](../docs/FRONTEND-DESIGN.md)、[人物渲染](../docs/FRONTEND-SKINS.md)或[原生性能采样](NATIVE-PERFORMANCE.md)。
