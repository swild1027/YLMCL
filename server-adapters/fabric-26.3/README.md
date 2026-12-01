# Fabric 26.3 在线世界回退点

验证组合：Windows 本地服、Java 25、Minecraft 26.3、Fabric Loader 0.20.1。组件只装在服务端。工作台负责启用、传入本次运行的会话、分块入库和恢复。它不接管第三方备份计划，不更改认证参数或名单。

**为什么不再装一套备份 Mod？** 这里需要的是游戏保存后的一份固定视图，不是另一套 Git 存储或定时器。这个薄适配器只使用 Fabric Loader 已提供的 Mixin，在专用服务器 tick 返回前运行；不需要 Fabric API。没有工作台会话或实际游戏/Loader 版本不匹配，不应用该钩子。正常世界 tick 因空服暂停后，仍能处理取点请求，不必关闭空服暂停。

组件调用 26.3 自身保存玩家并 flush 世界的接口，复用 Forge 路线的 `FrozenWorld.java` 和工作台原有的任务协议。只在复制、复读和目录核对完成后发布 `ready`；不会在失败时改读活目录。包括世界目录下的 `players/`、`dimensions/` 等内容，不包括外部认证服务、世界目录之外的模组状态或数据库。取点有游戏线程停顿和临时磁盘开销；这不是任意异步模组都能事务性恢复的声明。

## 构建和回归

- `uv run build.py <Fabric安装目录> <JDK25的javac.exe> <新输出JAR>`。编译用官方 26.3 服务器 bundler 及安装器生成的 0.20.1 libraries；只打包适配器、描述文件和许可。工作台内置 JAR 的 SHA-256 为 `dc76d493a2d5936e0a5e7811b24f9836480573c7c1290d3dc17bd13f6eef8ada`。
- `scripts/hot-backup-lab/fabric.mjs` 用正式工作台 RPC 实测暂停空服取点、白名单回环客户端在线移物和换维度、分别恢复两个完整副本并重新入服。参数依次是 scratch、管理器、Java 25、Fabric 安装目录、独立官方 26.3 客户端目录、客户端 native 库目录、已有测试服 eula.txt、**脱敏测试配置**。只复用明确列出的游戏设置，隔离测试的端口、认证和管理接口重新指定。
- 可用 `YLMCL_TEST_AUTHLIB` 指向官方 1.2.8 原件；探针校验 SHA-256 后另启一台白名单、online-mode=true 的本地服。认证元数据仅使用临时回环端点，不提供登录接口，验的是认证代理加载、正常开服、取点与配置保持，不把它当作第三方账号验收。
- 原生工作台回归复用 `scripts/server-suite-window-smoke.mjs --online-points-only`；设置 `YLMCL_FABRIC26_EXECUTABLE` 时，以官方单文件启动器和独立安装缓存替代 Forge 模板。
