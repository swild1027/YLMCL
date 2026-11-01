# YLMCL

A small, independent, non-commercial Minecraft: Java Edition launcher for Windows, built with Rust, Tauri and React.

> **Status: offline internal alpha.** The current build is verified on Windows x64 with vanilla Minecraft 1.20.1 and a manually selected Java 17. Microsoft sign-in, loader/modpack installs and prebuilt binaries are not available yet. See [Project status](#project-status).

## Why YLMCL

YLMCL is an experiment in building a launcher with clear boundaries: a Rust core owns version, install and launch rules; one application service is shared by the CLI and the desktop shell; and the React UI presents state instead of owning a second copy of it.

## What works today

- Native Windows desktop shell (Tauri + React) and a headless CLI sharing the same `ylmcl-app` service.
- Create and persist instances with stable IDs and offline player identities.
- Install vanilla Minecraft; the verified combination is 1.20.1, with atomic, cancellable and recoverable install jobs.
- Select an existing Java 17 installation manually; launch the game and track runtime sessions and logs.
- Content cache with leases and garbage collection; instance, install and runtime state survives restarts.
- Verified on the development machine: GUI install → title screen → test world → natural exit 0 → relaunch.
- Dark/light/system UI themes; preview and native modes are explicit, and native mode never silently falls back to mock data.

## Not yet implemented

- Microsoft account sign-in (OAuth device code) and online services.
- Fabric/Forge/NeoForge/Quilt/OptiFine installation.
- Mod, modpack, resource pack, shader or datapack browsing and installation.
- Automatic Java discovery/download; Java must be selected manually.
- Import from other launchers, server management and non-Windows platforms.
- Prebuilt installers or binaries.

UI preview pages are not claims of backend support. The current plan and delivery order are in [docs/ROADMAP.md](docs/ROADMAP.md).

## Architecture

```text
React UI → Gateway/DTO → Tauri commands ┐
                                        ├→ ylmcl-app (shared use cases)
CLI ────────────────────────────────────┘
```

The shell adapts system and transport concerns only; business rules, task state and persistence live in the Rust crates. The root Cargo workspace contains seven crates; `frontend/` contains the React UI and a separate Tauri workspace.

| Component | Responsibility |
|---|---|
| `ylmcl-core` | Version graph, loader adapters/registry, install and launch plans, instance schema |
| `ylmcl-storage` | Atomic files, verification, install transactions, committed-install receipts, file leases |
| `ylmcl-download` | Downloads, retries, source health, content cache and GC |
| `ylmcl-orchestrator` | Install orchestration, transaction ordering and natives publication |
| `ylmcl-contract` | Cross-entry DTOs, errors and shared serialization |
| `ylmcl-app` | Shared application service: install, instance, Java and launch/runtime use cases |
| `ylmcl-cli` | Headless CLI adapter |
| `frontend/` | React UI plus the Tauri shell (independent workspace) |

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for ownership and boundary details.

## Download

No prebuilt binaries are published yet. Build from source below; release packaging is planned.

## Build from source

Prerequisites:

- Windows x64
- Rust 1.89+ with the MSVC toolchain, C++ Build Tools and Windows SDK
- Node.js 22.12+ and the pnpm version pinned by the repository
- WebView2 runtime for the native shell

```powershell
cargo build --release -p ylmcl-cli --locked

cd frontend
pnpm install --frozen-lockfile
pnpm native:build
```

The native build runs the real backend; the browser preview is a separate mode. See [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) for the full workspace commands, offline/locked validation and runtime notes.

## Documentation

- [Roadmap](docs/ROADMAP.md) — current stage and delivery order
- [Architecture](docs/ARCHITECTURE.md) — crate boundaries, state ownership and hotspots
- [Compatibility](docs/COMPATIBILITY.md) — version, loader, import and runtime compatibility plan
- [Interfaces](docs/INTERFACES.md) — cross-module contract index
- [Development guide](docs/DEVELOPMENT.md) — build, test and maintenance entry
- [Contributing](CONTRIBUTING.md) — scope and verification expectations
- [Verification notes](docs/ACCEPTANCE-2026-11-01.md) — current acceptance snapshot and open release gates

## Project status

YLMCL is an offline internal alpha, not a finished public release. The current Windows x64 + vanilla 1.20.1 + Java 17 path has been verified on the development machine. The CPU budget and clean-Windows validation gates are still open; Microsoft sign-in is the next planned milestone. See the [roadmap](docs/ROADMAP.md) and [acceptance notes](docs/ACCEPTANCE-2026-11-01.md) before treating any build as a supported release.

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the development guide first. The project is currently maintained by one independent developer; response times may vary.

## License

No open-source license has been selected yet. The source is public for review and development; until a `LICENSE` file is added, default copyright rules apply and redistribution should be discussed with the maintainer. Third-party fixtures and assets remain subject to their own terms; see [fixtures/README.md](fixtures/README.md).

## Disclaimer

YLMCL is an independent community project. It is not affiliated with, endorsed by, or supported by Mojang Studios or Microsoft. "Minecraft" is a trademark of Mojang Synergies AB.

## 中文简介

YLMCL 是一个面向 Windows 的 Minecraft Java 版启动器，使用 Rust、Tauri 和 React 构建。当前处于离线内部 Alpha：已在本机验证 Windows x64 + 原版 1.20.1 + 手选 Java 17 的安装、启动、进入世界和二次启动链路；微软登录、加载器、整合包、自动 Java 和预编译发行包尚未完成。工程与构建说明见 [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)。