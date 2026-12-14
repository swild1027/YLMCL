# 本机客户端联动夹具

两份自编 Java 程序只在 `127.0.0.1` 交换固定文本；不包含 Minecraft 代码、素材或协议，不接受游戏 EULA。服务端测试入口使用与原版识别器匹配的类名，并用合成 `version.json` 声明 1.20.1。客户端只有收到本次测试服务的回执才写 `join-observation.txt`。错误地址不会发起连接。

同一服务端夹具会原样记录标准输入命令到 `terminal-commands.txt`，不执行命令（`stop` 仅退出夹具）。用独立的新夹具资料，可将下方测试过滤词换成 `operator_workbench_keeps`，验证概况重置的写入范围、快捷命令填入与显式发送的区别，以及终端历史对未发送文字的恢复。

解除管理测试只用服务端夹具。使用同样的签名套件、JDK 和新目录，把准备和验证过滤词分别换为 `prepare_local_detach_fixture`、`local_detach_checks_gates`，可重建两份同名隔离服务器及真实管理记录，测试解除和原目录重新登记。

由主仓以 PowerShell 和 JDK 17 构建到**新建的仓外测试目录**，`$env:YLMCL_OPERATOR_QA_ROOT` 指向该目录：

```powershell
$jdk = $env:YLMCL_COMPAT_JDK
$qa = $env:YLMCL_OPERATOR_QA_ROOT
$classes = (New-Item -ItemType Directory -Path (Join-Path $qa 'classes')).FullName
& "$jdk/bin/javac.exe" --release 17 -d $classes fixtures/gpui-local-client/net/minecraft/server/Main.java fixtures/gpui-local-client/JoinWitness.java
if ($LASTEXITCODE) { throw 'Witness compilation failed' }
'{"id":"1.20.1"}' | Set-Content -Encoding utf8NoBOM (Join-Path $classes 'version.json')
& "$jdk/bin/jar.exe" --create --file "$qa/join-witness-server.jar" --main-class net.minecraft.server.Main -C $classes net/minecraft/server/Main.class -C $classes version.json
if ($LASTEXITCODE) { throw 'Server witness packaging failed' }
& "$jdk/bin/jar.exe" --create --file "$qa/join-witness-client.jar" -C $classes JoinWitness.class
if ($LASTEXITCODE) { throw 'Client witness packaging failed' }

# 设置 YLMCL_OPERATOR_QA_SUITE 与 YLMCL_SUITE_PUBLIC_KEY：指向 QA 签名套件及其公钥。
cargo test --locked --manifest-path desktop-gpui/Cargo.toml --bin ylmcl-gpui prepare_local_client_join_fixture -- --ignored --nocapture
# 将 YLMCL_OPERATOR_QA_PROFILE 设为上方打印的 QA_DATA（仅使用新建资料）。
cargo test --locked --manifest-path desktop-gpui/Cargo.toml --features headless-ui --bin ylmcl-gpui local_client_join_goes -- --ignored --nocapture
```

5E 的 `local_client_join_goes` 还会在停服时从运行概况核对缺少的必需项，在测试剪贴板核对分享文本，再在出现差异后换一份已保存的声明。旧确认必须在客户端进程创建前失效。再次核对并选择继续后，读取合成 JVM 的回环见证。请为每个测试准备新资料，避免沿用上次的关联与声明。

## 扩展环境与入服声明测试

使用上述准备命令新建隔离资料，保持服务器离线。用 JDK 17 的 `jar --create` 将以下两个 `plugin.yml` 各自打包（不是可执行插件），只放到该夹具服务端目录的 `plugins/`：

| 文件名 | `name` | `version` | `main` | `depend` |
| --- | --- | --- | --- | --- |
| `private-base.jar` | `QAFoundation` | `'1'` | `qa.Foundation` | 无此字段 |
| `private-addon.jar` | `QAAddon` | `'1'` | `qa.Addon` | `[QAFoundation]` |

设置 `YLMCL_OPERATOR_QA_PROFILE` 为新建资料的 `QA_DATA`，将无头测试过滤词换成 `native_environment_tools_keep`。这个测试不启动服务器或客户端，检查的是真实签名请求、分享文本和两个工作区的控件行为。
