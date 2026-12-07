# YLMCL

YLMCL is an independent, non-commercial Minecraft: Java Edition launcher for Windows. The desktop app and CLI share a Rust application service. The desktop UI uses Tauri and React.

## Project status

The current development tree includes local instance discovery, Microsoft and offline accounts, a game and community resource catalog, modpack import, and Java discovery and installation. Installation and in-game results depend on the Minecraft, loader and Java combination. See the [current handoff](agents/CURRENT.md) for tested workflows and open items, and the [roadmap](docs/ROADMAP.md) for planned work.

The **v0.1.0 early preview** shipped a portable Windows x64 desktop executable, CLI and SHA-256 checksums. Its [release report](docs/archive/README.md#history-7bff262859) identifies the artifacts, sampled combinations and verification limits for that release.

## Development

The Git repository is the source of truth. Clone the repository and work on `main`; install the documented toolchains and restore locked dependencies. Local SDKs, private server samples, signing keys, build caches and QA workspaces are not prerequisites for a normal build. No specific drive letter or user profile is required.

- [Build, run and test](docs/DEVELOPMENT.md) — prerequisites, commands by change type and Windows desktop verification.
- [Workspace and GitHub source snapshot](docs/WORKSPACE.md) — keep downloads and build outputs out of the source payload; review the build prerequisites for an exported snapshot.
- [Architecture](docs/ARCHITECTURE.md) and [interfaces](docs/INTERFACES.md) — module ownership, shared contracts and entry points.
- [Architecture research report](docs/ARCHITECTURE-REPORT.md) — proposed deployment engine, trade-offs, publication model and phased validation (Chinese).
- [Compatibility](docs/COMPATIBILITY.md) and [sample support matrix](fixtures/m3/support-matrix.json) — design boundaries and evidence for specific combinations.
- [Contributing](CONTRIBUTING.md) — local commits and pull requests. Issues and pull requests are welcome.

## License

No open-source license has been selected yet. The source is public for review and development; until a `LICENSE` file is added, default copyright rules apply and redistribution should be discussed with the maintainer. Third-party fixtures and assets remain subject to their own terms; see [fixtures/README.md](fixtures/README.md).

## Disclaimer

YLMCL is an independent community project. It is not affiliated with, endorsed by, or supported by Mojang Studios or Microsoft. "Minecraft" is a trademark of Mojang Synergies AB.

## 中文简介

YLMCL 是面向 Windows 的 Minecraft Java 版启动器，提供游戏实例、账号、下载、整合包与 Java 管理。开发从[构建与验证](docs/DEVELOPMENT.md)开始，已验收的组合及待办见[当前交接](agents/CURRENT.md)。

开工前的功能范围、架构和阶段验收见[客户端总工程计划书](docs/CLIENT-ROADMAP.md)与[服务端套件总工程计划书](docs/SERVER-ROADMAP.md)。
