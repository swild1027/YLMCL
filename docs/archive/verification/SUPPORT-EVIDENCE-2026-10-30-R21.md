# R21 支持证据台账：实例持久化、运行会话与互斥

日期：2026-10-30（Asia/Shanghai）。执行者：ds-executor。
代码基线：`2dbf7a4` 上的本轮工作树；期间协作者提交 `26309df`（前端进度刷新，不涉及本切片）。本轮改动尚未提交。
环境：Windows x64 10.0.26300；Rust MSVC debug 构建；网络可达 Mojang 官方 manifest。
本地证据目录：`target/r21-evidence/`（构建产物，不作为唯一证据；关键输出行已抄录在本文）。
Java：本机原先没有 Java。为验证真实进程，下载并解压了 Zulu JRE 8.0.512 与 17.0.21 到 `target/r21-evidence/jre8|jre17`，仅作测试运行时，不是项目依赖。

状态口径：
- 已验证：本轮在该环境实际执行并得到可复现输出。
- 仅结构：只有代码/测试结构或离线计划证据，没有真实网络/进程。
- 未验证：没有执行，不能据此声明支持。

本轮独立验证（2026-10-30，脱敏后的最终日志在 `target/r21-*-final*.log`）：

```text
cargo test --workspace --offline --locked -- --test-threads=1
  -> 352 passed / 0 failed / 1 ignored（22 个非空 target；R20 地板 306）
cargo clippy --workspace --all-targets --offline --locked -- -D warnings
  -> exit 0
cargo fmt --all -- --check -> exit 0
cargo check --manifest-path frontend/src-tauri/Cargo.toml --offline --locked -> exit 0
cargo fmt --manifest-path frontend/src-tauri/Cargo.toml -- --check -> exit 0
```

ignored 仍是既有的联网冒烟项；没有删除、跳过或弱化任何旧测试。

## 1. 跨样本矩阵

| 组合 | 下载 | 安装 | 管理 | 启动 |
| --- | --- | --- | --- | --- |
| 1.8.9（老式）/ Windows x64 / Zulu 8 | 已验证 | 已验证 | 已验证 | 已验证（进程级）；标题/世界未验证 |
| 1.20.1（现代）/ Windows x64 / Zulu 17 | 已验证 | 已验证 | 已验证 | 已验证（进程级）；标题/世界未验证 |

两个组合都使用官方 manifest、标准版本文档和现有安装/启动路径，没有版本特判。

## 2. 下载

验证命令（两个实例分别执行）：

```powershell
target\debug\ylmcl-cli.exe instance install --data-dir target\r21-evidence\data --id <ID> --cache target\r21-evidence\cache --download-source auto
```

关键输出：

```text
1.8.9 : installed=760 skipped=12 bytes=145856984
1.20.1: installed=3642 skipped=23 bytes=629957598
```

第二次安装同一 1.8.9 实例时：

```text
installed=0 skipped=772 bytes=0
```

结论：官方源下载、校验、缓存命中和零字节重复下载均已验证。断网路径未单独执行；网络错误由已有下载回归覆盖，本轮未用真实断网冒充已验证。

## 3. 安装

同一实例连续安装两次（第一次新建，第二次全跳过）：

```text
# 第一次
installed=760 skipped=12 bytes=145856984
# 第二次
installed=0 skipped=772 bytes=0
```

1.8.9 的两个实例各自完成了两次安装。以 Zulu 实例为例：第一次 `760` 新装 / `12` 跳过，第二次 `0` 新装 / `772` 跳过。随后为验证组件/来源检查未破坏正常安装，又做了一次全跳过安装；最终 `instance show` 输出：

```text
installed: true
install_revision: 3
```

提交 marker 仍位于标准版本目录内，未改落盘序列、marker 语义或事务记账。

## 4. 管理

真实验证：

```powershell
target\debug\ylmcl-cli.exe instance create --data-dir target\r21-evidence\data --name "R21 Old 1.8.9 Zulu" --version 1.8.9 --player-name R21Old --java <JRE8>\bin\java.exe --json
target\debug\ylmcl-cli.exe instance list --data-dir target\r21-evidence\data --json
target\debug\ylmcl-cli.exe instance list --data-dir target\r21-evidence\data --json
```

两次独立进程输出逐字节一致（`cmp` 返回 0，打印 `LIST_IDENTICAL`），选中实例保持为：

```text
"selected_instance_id":"i-18e343e8ced16a68-0"
```

真机列表：

```text
instances: 3 selected=i-18e343e8ced16a68-0
i-18e343968067d4cc-0 name="R21 Old 1.8.9" version=1.8.9 installed=true selected=false
i-18e343e8ced16a68-0 name="R21 Old 1.8.9 Zulu" version=1.8.9 installed=true selected=true
i-18e343f7b123e3d8-0 name="R21 Modern 1.20.1" version=1.20.1 installed=true selected=false
```

实例目录来自稳定 ID（`instances/<ID>/game`），与显示名、版本 ID 均无关；改名只重写文档。测试证据：
`instance_id_is_independent_of_name_and_version`、`renaming_an_instance_does_not_move_its_directory`、
`the_cli_lists_the_same_instance_and_selection_after_a_restart`。

旧 schema 与未知形式证据：
`a_legacy_instance_document_is_migrated_to_the_current_schema`（schema 0 → 1，目录迁移到 ID，未知字段保留）、
`an_unknown_instance_schema_is_preserved_and_reported`（schema 999 报错且文件逐字节不变）、
`an_unreadable_session_record_is_preserved_and_reported`。

## 5. 启动

复现命令：

```powershell
target\debug\ylmcl-cli.exe instance launch --data-dir target\r21-evidence\data --id <ID> --wait --timeout 20000 --json
target\debug\ylmcl-cli.exe instance launch --data-dir target\r21-evidence\data --id <MODERN_ID> --wait --timeout 30000 --json
```

真实 Java 进程（1.8.9 + Zulu 8，`--wait --timeout 20000`）的会话日志包含：

```text
[Client thread/INFO]: Setting user: R21Old
[Client thread/INFO]: LWJGL Version: 2.9.4
[Client thread/INFO]: Sound engine started
[Client thread/INFO]: Created: 512x512 textures-atlas
...
state: terminated
exit_code: -
reason: timeout
process_alive: false
```

真实 Java 进程（1.20.1 + Zulu 17，`--wait --timeout 30000`）同样完成 LWJGL/资源加载，随后按超时终止：

```text
[Render thread/INFO]: Sound engine started
[Render thread/INFO]: Created: 1024x512x4 minecraft:textures/atlas/blocks.png-atlas
...
state: terminated
exit_code: -
reason: timeout
```

退出码路径：另起一次 1.8.9 `--wait` 会话，进程进入资源加载后由外部 `taskkill /F` 结束；CLI 返回：

```text
"exit_code":1
"session_id":"s-18e34404847bb240-0"
```

该次会话被记录为 `state=exited`、`reason=natural_exit`。启动器只观察子进程退出，无法区分“外部强制结束”与“游戏自行退出”；这是已知残留，不把该次退出当作正常游戏退出验收。

运行中跨进程查询（另一个 CLI 进程）：

```json
{"session_id":"s-18e34404847bb240-0","state":"started","pid":68460,"owner_pid":31508,"process_alive":true,"owned_by_this_process":false}
```

同一时刻从另一进程发起实例安装被拒绝：

```text
EXIT=2
invalid_argument: instance scope i-18e343e8ced16a68-0 is locked by another launcher process; installs and runs on one instance cannot overlap
```

同一 game 目录的旧入口也被同一把锁拒绝（30s 会话进行中立即执行）：

```powershell
target\debug\ylmcl-cli.exe install --version 1.8.9 --game-dir target\r21-evidence\data\instances\<ID>\game --cache target\r21-evidence\cache --json
```

```text
EXIT=2
invalid_argument: instance scope ...\instances\i-18e343e8ced16a68-0\game\.ylmcl is locked by another launcher process; installs and runs on one instance cannot overlap
```

故障路径（Java 缺失）已实测：

```text
error: invalid_argument: no Java 8 runtime answered; inspect: ...\jdk8u504-b01-jre\bin\java.exe (explicit --java: no such executable) ...
EXIT=2
```

结论：进程身份、实例归属、日志位置、started/exited/terminated 状态、退出码、超时原因和跨进程互斥已验证。标题画面、测试世界和正常从游戏内退出仍属 M1-5，未验证。

## 6. 实例文档与迁移表

当前 schema 1 字段：

```text
schema_version, id, name, source{kind,id,adapter?,note?},
components[{id,version,source?}], java{path,major?},
identity{name,uuid}, memory_mb?, layout{game},
install_revision, last_install{transaction_id,marker,files_installed,
files_skipped,bytes_downloaded,installed_unix_ms}?,
created_unix_ms, updated_unix_ms, 顶层未知字段
```

| 读入形式 | 规则 |
| --- | --- |
| 无 `schema_version` / 0 | 读 `name/display_name/title`、`version/game_version/minecraft_version/gameVersion`、`java`（字符串或 `{path,major}`）、`player_name/player/identity`、`source`、`layout`、`components`；生成或沿用合法 ID；先移到 `<id>` 目录，再原子写 schema 1；顶层未知字段保留，无法识别的 `java`/`components` 以 `legacy_java`/`legacy_components` 保留；旧 `game` 组件由顶层版本替换，其他组件保留 |
| schema 1 且目录名≠ID | 目标不存在时把目录移到 ID；目标已存在则报错并保留 |
| schema 1 未知顶层字段 | 原样保留 |
| schema 1 未知嵌套字段 | 当前 DTO 会丢弃（见 §7 残留） |
| schema > 1 | 报 `unknown schema_version`，文件逐字节不动，列在 issues |
| JSON/必需字段损坏 | 报错、文件不动、列在 issues |
| launcher.json schema 不支持 | 报错且 `select` 不覆盖 |

## 7. 结构保证 vs 实测侥幸

结构保证（由代码与测试固定）：
- 实例目录只从验证过的稳定 ID 派生；显示名/版本 ID 不参与目录名。
- schema 版本不认识就报错并保留文件；schema 0 的迁移、layout 继承、组件保留和目录迁移有测试。
- 实例入口与旧 `--game-dir` 入口把同一 game 目录规范化成同一把锁（`.ylmcl-runtime.lock`）；内存登记 + Windows 独占/Unix flock 拒绝第二个安装/运行。
- 运行中的会话记录可从另一个进程读取；实例安装后修订和 `last_install` 原子写回。
- 会话文档原子写入；超时会记 `terminated/timeout`，自然退出会记 `exited` + 退出码。
- 实例声明了本 build 不能安装/启动的组件（例如 loader）或非 official 来源时明确拒绝，不静默按原版处理。

实测侥幸/环境相关：
- 两个 Minecraft 版本在本机完成资源加载，但未人工确认标题画面或世界；不能据此声称 M1 完成。
- `taskkill /F` 的退出码 1 被归为 `natural_exit`；外部终止无法区分。
- 运行中会话的 owner 进程若被系统复用 PID，旧记录可能被误判为仍被另一个启动器拥有；没有进程句柄重连。
- 启动器在 spawn 成功、会话文档落盘前崩溃的极小窗口仍可能留下无记录进程。
- 无法解析的会话记录会阻止该 game 目录的新安装/运行；当前没有强制结算命令，只能在确认无游戏进程后手动移走该记录。
- schema 1 的顶层未知字段会保留；但 `components`/`source` 内部的未知嵌套字段会在安装修订重写文档时按当前 DTO 丢弃（schema 版本尚未用于这类扩展）。
- `.ylmcl-runtime.lock` 会留在 game 目录根部（不删除以避免 unlink 竞态）；它不含用户数据。
- `versions/<version>` 仍是实例内标准游戏内容布局，不是实例身份；raw version 目录名仍由 `safe_name` 清洗，Windows 保留名未单独加固。
- 缓存共享、跨进程并发安装的完整性仍受 A05 既有边界约束；本轮只证明同实例安装/运行互斥。

## 8. 未覆盖

- GUI/Tauri 的实例页与会话订阅（下一轮）。
- 加载器/整合包全量安装。
- 真实断网、磁盘满、损坏 JRE 的退出矩阵。
- 1.8.9/1.20.1 的标题画面与测试世界人工取证。
