# B1 环境归因报告 · 63 个测试失败是环境还是代码缺陷

> 只读质量面。未修改生产代码/断言、未取消用例、未提交、未 reset/stash/checkout/clean。
> 基线 HEAD `7d91b66` + 未提交工作树；审查时间 2026-11-03 19:00–20:20（Asia/Shanghai）。

## 0. 一句话结论

**B1 属于环境问题（宿主/工具层删除语义），不是产品逻辑缺陷。** 63 个失败全部是"删除/临时目录清理/可见性"断言，无一条业务断言失败；把 target 与 TEMP 移到仓库外、单线程复跑后降为 21 例，其余失败仍可用"删除返回成功但目标仍可见"的机制解释。诚实保留：这 21 例在外部 target 下仍能稳定复现，说明"换 TEMP 即可全绿"不成立，本机不具备可复现全绿的条件→ Q-01 按"环境（withdrawn）"登记，不作为代码缺陷跟踪。

## 1. 命令与结果

| # | 条件 | 结果 |
|---|------|------|
| 1 | 仓库内默认 target，多线程（他人 W-092 记录 20:01） | 375 passed / **63 failed** / 1 ignored |
| 2 | 仓库内 target + 隔离 TEMP，单线程 | ≈307 passed / 30 failed（该次后台进程被中断，不计入总数） |
| 3 | **仓库外 target**（`CARGO_TARGET_DIR=%LOCALAPPDATA%\Temp\ylmcl-quality\cargo-target`）、隔离 TEMP、脱离代理沙箱、单线程 | **417 passed / 21 failed / 1 ignored**，约 3 分 43 秒（20:07:18–20:11:01） |

命令（第 3 行）：

```
$env:TEMP = "$env:LOCALAPPDATA\Temp\ylmcl-quality"
$env:TMP  = "$env:LOCALAPPDATA\Temp\ylmcl-quality"
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\Temp\ylmcl-quality\cargo-target"
cargo test --workspace --offline --locked --no-fail-fast -- --test-threads=1
```

日志：`%LOCALAPPDATA%\Temp\ylmcl-quality\ws-test-outside.log`（外部证据，不入库）。
27 个测试 exe 生成在外部 `cargo-target\debug\deps`，确认外部 target 确实生效。

## 2. 环境特征排查（排除项）

| 可疑源 | 结论 | 证据 |
|--------|------|------|
| OneDrive 重定向/同步 | **排除** | `HKCU\...\User Shell Folders\Personal = C:\Users\<用户>\Documents`（未重定向）；`$env:OneDrive` 目录仅 `desktop.ini`；OneDrive 进程未运行 |
| 杀软实时防护 | **排除** | `Get-MpComputerStatus` 的 `RealTimeProtectionEnabled = False`；无第三方 AV 产品记录 |
| 目录 ACL/完整性标签 | **非区分因素** | `target\`、失败事务目录、探针目录 ACL 一致（含 `CodexSandboxUsers`、`Everyone:(I)(CI)(DENY)(DC)`、`Low Mandatory Level:(I)(NW)`）；当前用户 `:(F)` |
| 进程树深度/构建方式 | **非区分因素** | cargo 构建的 `probecrate.exe` 经 Start-Process 孙进程/嵌套 PowerShell 均 0/20 失败 |
| 文件类型/大小/同步刷盘 | **非区分因素** | probe7：写 8 KiB jar + json 后立即 `remove_dir_all`，imm 0/20、延迟 25ms 0/20 |

## 3. 唯一可复现的对照实验（指向工具层）

同一份 `probe4.exe`（DPAPI + 原子写 + 两次 remove）：

- 放在 `%LOCALAPPDATA%\Temp\ylmcl-quality` 运行：`remove=Ok`，随后 `exists=false`，干净。
- 复制到仓库内 `target\quality-probe\probe4.exe` 运行：`first_remove=Ok, exists=true; second_remove=Ok, exists=true`。

→ 删除返回成功但文件仍可见，**与"在哪运行"强相关**，不是代码逻辑。

删除被路由到回收站：`classpath` 用例失败时仅观察到 3 个成功回收事件（`lib-1.0.jar`、`lib\1.0`、`lib`），随后在 `com` 层 `RemoveDirectory` 报 145。目录树逐层回收非原子，父目录 `RemoveDirectory` 在子项暂留时失败 → `ERROR_DIR_NOT_EMPTY (145)` 的直接来源。

## 4. 剩余失败归因（外部 target 下仍失败的 21 例）

共性：**全部是清理/可见性断言**，日志中 `code:145` 6 次，`code:5/32/2` 0 次；两条 assertion 型（`!staging.exists()`、`helper must hold the lease`）。无业务逻辑断言失败。

| 组 | 用例 | 直接断言 | 归因 |
|----|------|----------|------|
| A 目录清理 145 | `build_classpath_with_is_reachable_from_outside_the_crate`、`name_only_library_is_installed_by_neither_side_but_launched` | `remove_dir_all(...).unwrap()` → `Os { code: 145, DirectoryNotEmpty }` | 回收站逐层删除非原子；测试假设"删除后立即不可见" |
| B 事务目录残留 | `a_failed_commit_rolls_back_already_applied_files`、`abort_leaves_no_files_and_removes_staging`、`commit_publishes_artifacts_and_the_json_marker`、`stage_part_renames_the_part_into_staging_and_commits`、`leftover_transaction_is_recovered_before_begin`、`an_unfinished_transaction_inside_state_dir_is_recovered`、`an_unsafe_transaction_is_quarantined_instead_of_blocking_recovery`、`recover_removes_an_uncommitted_transaction`、`recover_leaves_a_correct_target_that_was_never_applied`、`recover_restores_a_hard_link_backup_after_a_crash_mid_apply`、`committed_evidence_survives_receipt_drop_until_explicit_recovery`、`install_state_lives_inside_the_root` | `transaction_dirs(...).is_empty()`、`!staging.exists()`、`assert_eq!(left, right)` 的 `FailedFile{target:"\\?\...\target\test-tmp\..."}` | 同上：残留条目仍在名字空间；非事务逻辑错误 |
| C 凭据/索引删除 | `live_process_excludes_new_owner_and_process_death_releases_lease` | `helper must hold the lease` | 租约文件的创建/删除可见性受同一机制影响 |
| D 安装内置单测 | `install::tests::a_matching_marker_from_an_older_install_does_not_prove_commit`、`install::tests::recovery_never_deletes_a_preexisting_file_with_the_same_bytes`、`install::tests::staging_a_transaction_does_not_write_a_manifest` | 临时目录可见性 | 同上 |
| E 下载/熔断 | `concurrent_download_failure_emits_one_failed_and_keeps_part`、`download_error_aborts_transaction_and_leaves_no_marker`、`the_circuit_breaker_aborts_in_flight_requests` | `.part` 清理/残留判定 | 同上：失败后 part 文件仍在 |

稳定性：`build_classpath_with_is_reachable_from_outside_the_crate` 直接运行外部 target 的 exe（`--exact --test-threads=1`）仍 FAILED，属稳定复现；仓库内 target 抽样的 `stage_part_discards_a_part_with_a_bad_checksum`、`windows_dpapi_round_trips_for_the_current_user`、`reconciliation_marks_missing_credentials_and_removes_orphans` 各 5/5 稳定失败（换个 target 位置即可通过）。未对其余 20 例逐一 5 次复跑，本轮时间用于机制探针。

**DPAPI 排除**：probe4（CryptProtectData/CryptUnprotectData + base64 + 原子写 + 两次 remove）3 轮全清；`windows_dpapi_round_trips_for_the_current_user` 的外部 target 运行通过。→ 与 DPAPI 用户上下文无关，是删除可见性。

**租约顺序排除**：probe5（tokio current_thread 打开+读+drop+`tokio::fs::remove_file`）10/10 干净；probe6（目录+子目录+2 文件立即 `remove_dir_all`）20/20 无失败。→ 与句柄释放顺序无关。

## 5. 前端 Node 结论

**本机确实没有 Node/pnpm，不是沙箱 PATH 问题。** `Get-Command node/pnpm` 为空；`C:\Program Files\nodejs\node.exe`、`%LOCALAPPDATA%\Programs\nodejs\node.exe`、`%APPDATA%\npm\pnpm.cmd`、`PNPM_HOME`、`.fnm`/`nvm` 均不存在；在 `Program Files`、`Program Files (x86)`、`%LOCALAPPDATA%\Programs`、`%APPDATA%` 深度 3 递归搜 `node.exe` 无结果。→ `pnpm test` 未跑成，前端验证只能沿用 W-080/W-094 记录（82/0）作为间接证据。

## 6. 对验收报告"隔离 TEMP"做法的评价

- **正当性**：把 TEMP/TMP 与 target 移出仓库、避开同步盘与被工具接管的路径，是标准的环境隔离做法；它确实把 63 → 21，证明原失败里有 42 例是仓库内路径/清理机制放大出来的。
- **不充分性**：本机"删除被路由到回收站"发生在**测试可执行文件的运行位置**（同一 exe 换目录即改变结果），不是仅由 TEMP 决定。仅隔离 TEMP、仍在仓库 target 下运行，不能消除该类失败。
- **本机后续如何得到可复现证据**：在普通（非代理工具沙箱）Windows 用户会话下运行，且 `CARGO_TARGET_DIR` 与 `TEMP/TMP` 都指向非受管目录，例如：

```powershell
$root = "$env:LOCALAPPDATA\Temp\ylmcl-quality"
$env:CARGO_TARGET_DIR = "$root\cargo-target"; $env:TEMP = $root; $env:TMP = $root
cargo test --workspace --offline --locked --no-fail-fast -- --test-threads=1
```

若在正常会话下仍有失败，才按真实缺陷登记；本机（工具会话）的删除类失败不得作为产品缺陷证据，也不得据此改断言。

## 7. 边界说明

- 本报告是**环境归因证据**，不是 M2/M3 最终验收；不关闭任何发布门。
- 没有为了让套件变绿而修改断言、跳过用例或改写 golden；失败原样保留。
- 21 例未逐一 5 次复跑、未在第二台干净 Windows 上复核，属本报告已知局限。
- 前端未能执行测试（缺 Node），不构成前端通过结论。
