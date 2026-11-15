# YLMCL

A small, independent, non-commercial Minecraft: Java Edition launcher for Windows, built with Rust, Tauri and React.

> **v0.1.0 is an early preview release.** The code integrates Microsoft accounts, desktop instances, multi-version metadata, real Forge/NeoForge installers, local Modrinth packs and version-isolation policies. Not every combination has completed title-screen, world, online-session or clean-Windows verification. See the [v0.1.0 release report](docs/archive/2026-11-15-workspace/candidate/docs/RELEASE-V0.1.0.md) for exact evidence and limitations.

## Why YLMCL

YLMCL uses clear boundaries rather than separate business implementations for each frontend: a Rust core owns version, install and launch rules; one application service is shared by the CLI and desktop shell; and React presents authoritative state instead of keeping a second business model.

## What is implemented

- A native Windows desktop shell and a headless CLI sharing `ylmcl-app` and the same wire contract.
- Persistent instances with stable IDs, explicit offline identities, Java selection, component declarations and install revisions.
- Microsoft device-code authorization, Xbox/Minecraft entitlement and Java-profile checks, explicit account selection/removal and on-demand refresh.
- CurrentUser DPAPI credential storage. Clearing account selection preserves the account while allowing an explicit offline launch; an account-read failure never silently selects an online or offline identity.
- Atomic, cancellable and recoverable installation with verified content caches, leases and garbage collection.
- Standard-version metadata for the sampled vanilla 1.8.9, 1.20.1 and 1.21.1 combinations. Real installation evidence exists; 1.8.9 launch still requires a Java 8 environment.
- Fabric source/component resolution and installation. The sampled Fabric 0.20.1 combination currently stops in the loader's remap write path and is not claimed as playable.
- Real Forge 1.20.1-47.2.0 and NeoForge 1.21.1-21.1.265 installer execution with validated products. Their full in-game flows remain separate evidence items.
- Local Modrinth `.mrpack` parsing and import into a new managed instance, including hash verification and user-owned overrides.
- Five version-isolation policies with an instance override. Writable game data can be separated while libraries, assets and verified caches remain shared; existing user files are never silently migrated or merged.
- Explicit preview/native separation. Native mode does not silently fall back to mock data.

The [support matrix](fixtures/m3/support-matrix.json) records the evidence level of each sampled combination. Parsing, installation, process creation, reaching a title screen and entering a world are deliberately different claims.

## Not yet implemented

- Quilt/OptiFine support, arbitrary loader combinations or complete mod dependency management.
- Community resource browsing, automatic Java discovery/download, online modpack browsing or import from other launchers.
- Server management, non-Windows packages, signed installers, automatic updates or a public update service.

## Download

The v0.1.0 package contains a portable Windows x64 desktop executable, a CLI and SHA-256 checksums. It is not a signed installer and does not certify another machine or a clean Windows installation. Exact local artifact paths and verification results are indexed in the [v0.1.0 release report](docs/archive/2026-11-15-workspace/candidate/docs/RELEASE-V0.1.0.md).

## Build from source

Prerequisites:

- Windows x64
- Rust 1.89+ with the MSVC toolchain, C++ Build Tools and Windows SDK
- Node.js 22.12+ and the pnpm version pinned by the repository
- WebView2 runtime for the native shell
- A compatible, manually selected Java runtime for each game or external installer

```powershell
cargo build --release -p ylmcl-cli --locked

cd frontend
pnpm install --frozen-lockfile
pnpm native:build
```

The native build runs the real backend; browser preview is a separate mode. See [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) for locked validation and runtime notes.

## Architecture

```text
React UI → Gateway/DTO → Tauri commands ┐
                                        ├→ ylmcl-app (shared use cases)
CLI ────────────────────────────────────┘
```

The shell adapts system and transport concerns only; business rules, task state and persistence live in the Rust crates. The root Cargo workspace contains seven crates; `frontend/` contains the React UI and a separate Tauri workspace.

| Component | Responsibility |
|---|---|
| `ylmcl-core` | Version graph, loader adapters/registry, install/launch plans and isolation decisions |
| `ylmcl-storage` | Atomic files, verification, install transactions, committed-install receipts and file leases |
| `ylmcl-download` | Downloads, retries, source health, content cache and GC |
| `ylmcl-orchestrator` | Install orchestration, constrained installer execution, transaction ordering and natives publication |
| `ylmcl-contract` | Cross-entry DTOs, errors and shared serialization |
| `ylmcl-app` | Shared account, install, instance, import, Java and launch/runtime use cases |
| `ylmcl-cli` | Headless CLI adapter |
| `frontend/` | React UI plus the Tauri shell (independent workspace) |

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/INTERFACES.md](docs/INTERFACES.md) for ownership and compatibility boundaries.

## Documentation

- [Current handoff](agents/CURRENT.md) — actual main/candidate and next work
- [Roadmap](docs/ROADMAP.md) — product scope and future work
- [M3/M4 delivery plan](docs/archive/2026-11-15-workspace/candidate/docs/M3-M4-PLAN.md) — compatibility and isolation packages
- [M5 plan](docs/archive/2026-11-15-workspace/candidate/docs/M5-DOWNLOAD-COMMUNITY-PLAN.md) — planned download, community and assistance features; not v0.1.0 commitments
- [Compatibility](docs/COMPATIBILITY.md) — full-flow compatibility constraints
- [Development guide](docs/DEVELOPMENT.md) — build, test and maintenance entry
- [M2 verification notes](docs/archive/verification/ACCEPTANCE-M2-2026-11-03.md) — historical Microsoft-account evidence
- [Historical v0.1.0 release report](docs/archive/2026-11-15-workspace/candidate/docs/RELEASE-V0.1.0.md) — current integrated evidence and limitations

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the development guide first. The project is currently maintained by one independent developer; response times may vary.

## License

No open-source license has been selected yet. The source is public for review and development; until a `LICENSE` file is added, default copyright rules apply and redistribution should be discussed with the maintainer. Third-party fixtures and assets remain subject to their own terms; see [fixtures/README.md](fixtures/README.md).

## Disclaimer

YLMCL is an independent community project. It is not affiliated with, endorsed by, or supported by Mojang Studios or Microsoft. "Minecraft" is a trademark of Mojang Synergies AB.

## 中文简介

YLMCL 是一个面向 Windows 的 Minecraft Java 版启动器，使用 Rust、Tauri 和 React。v0.1.0 是早期预览版，集成微软账号、受保护凭据、实例管理、多版本元数据、真实 Forge/NeoForge 安装器、本地 Modrinth 整合包导入与版本隔离策略。不同组合的启动、世界、在线会话和干净 Windows 验证范围不同，详见 [v0.1.0 发布报告](docs/archive/2026-11-15-workspace/candidate/docs/RELEASE-V0.1.0.md)；不要把预览版当作所有组合均已通过的可玩性认证。
