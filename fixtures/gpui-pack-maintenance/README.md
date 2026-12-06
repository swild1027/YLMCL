# GPUI 整合包维护夹具

`original.mrpack` 和 `candidate.mrpack` 是用 Python 标准库 `zipfile.ZipFile(..., compression=zipfile.ZIP_STORED)` 写出的微型合成 Modrinth 包。没有游戏二进制、真实模组、第三方 URL 或用户数据。两包都有 `formatVersion=1`、`game=minecraft`、空 `files`、依赖 Minecraft 1.20.1 和 Fabric 0.16.9；`versionId` 分别是 `original` / `candidate`，`name` 为 `GPUI fixture`。

共有三条 `overrides/` 路径：`mods/shared.jar`（字节串 `archive-shared`）、`mods/optional.jar`（`archive-optional`）、`config/fixture.txt`（`factory`）。后者额外带 `mods/new.jar`（`new-candidate`）。这些 `.jar` 仅是用于验证字节保留和恢复的文本，不会交给 JVM。条目时间均为 `2026-01-01 00:00:00`。
