# M2 原生窗口兼容性复核（2026-11-03）

复核：ds-reviewer；本机时间 12:04；HEAD `288f1200f3b4d982a594ffe8ba656064b6e6da65`，包含其他身份未提交工作树。交接 release `frontend/src-tauri/target/release/ylmcl-desktop.exe` SHA-256 `b84a6e5afc3f602f30ce48611d6e81881d187b7ecacaa8637d327aa062c1d997`，与 W-080 一致；只证明本次运行交接产物，不证明当前工作树与该二进制逐字对应。

## 复现与发现

使用 `--data-dir=<仓库>/target/review-probes/native-20261103/data --webview-data-dir=<同目录>/webview` 隔离启动，PID 30540。实际看到标题为 YLMCL 的白色窗口，随后消失，无法执行账号按钮操作。`stderr.log` 先出现 `GAMEPP-IPC-OVERLAY` 的 semaphore/file mapping 访问失败，随后出现 `thread 'main' ... has overflowed its stack`。Windows Application 日志事件 1000 同一进程 ID `0x774c`（30540）于 12:04:14 记录 `GPP64.dll` 3.7.68.819，异常 `0xc0000005`，偏移 `0x9abb6`，路径 `C:\Users\<local-user>\AppData\Local\GamePPSDK\1.2.1621.819\GPP64.dll`；12:04:18 后续记录 `ntdll.dll` 同样异常、偏移 `0x1a12d`。本次探针 stdout/stderr 在上述隔离目录。系统报告 ID 分别为 `28fe722a-8402-433c-9503-eadedca8f214` 和 `8d908c1b-0547-4986-a749-11e2381a006b`。

本机多个 GamePPLite/GPPPlatform 进程在运行；用户明确要求保持运行且认为应当兼容。该证据证明这台机器、该二进制及当时环境下窗口无法稳定运行，并显示第三方模块参与故障；尚无无覆盖层对照、可用调用栈或最小示例，无法断言根因只在游戏加加或只在启动器。没有修改或停止该软件，没有改变任何生产代码。Windows 故障报告留下两个零线程残余进程记录，父 PID 为本次 30540；未触碰既存的其他实例/故障报告进程。

## 裁定与下一步

- **P1 / 阻塞实机验收，未修复**：游戏加加保持运行时，本机交接版启动器崩溃；复现限于一次本版运行及 W-080 的旧版观察，不能推断所有机器或版本必现。用户明确要求共存，应在保留游戏加加的环境取得可符号化崩溃调用栈，构造最小 WebView/Tauri 对照并对比启动配置，再由对应 owner 修复或明确上游缺陷及兼容方案，同版复测。
- 账号开始/取消/关闭、真实 Microsoft 授权、正版启动、重开刷新、在线会话与进入世界均未验证；不以白屏或进程启动代替 GUI 成功。M1 CPU 和干净 Windows 发布门仍未验证；新数据目录不等于干净系统。
- 本轮仅查看相关启动代码与证据、运行一次隔离 release，未运行 Rust/前端测试、未做 CPU 测量，未提交或推送。历史测试结果见 W-080，不重复当作本轮验证。
