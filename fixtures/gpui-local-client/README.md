# 本机客户端联动夹具

两份自编 Java 程序只在 `127.0.0.1` 交换固定文本；不包含 Minecraft 代码、素材或协议，不接受游戏 EULA。服务端测试入口使用与原版识别器匹配的类名，并用合成 `version.json` 声明 1.20.1。客户端只有收到本次测试服务的回执才写 `join-observation.txt`。错误地址不会发起连接。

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
