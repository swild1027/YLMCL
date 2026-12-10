# Launch plan fixtures

These fixtures lock the legacy WinForms launcher behavior before the Tauri/Rust
rewrite. `golden/launch-plans.json` is generated from the old C# code, not from
the Rust implementation.

The public launch inputs below are normalized compatibility records: they
retain launch arguments, version facts and integrity references, not original
publisher comments, executable game code or resources. Exact upstream M4
archive JSON is restored locally from digest-pinned inputs (see [M4](m4/README.md)).

## Scenarios

| Scenario | Folder | What it covers |
| --- | --- | --- |
| `vanilla-1.20.1` | `1.20.1` | modern vanilla, asset index, natives |
| `forge-1.20.1-47.4.10` | `1.20.1-forge-47.4.10` | `inheritsFrom`, Forge module path, isolated game dir |
| `fabric-26.2-0.19.5` | `26.2-Fabric 0.19.5` | Fabric split native layout |
| `modpack-atm10` | `ATM10` | merged modpack JSON, NeoForge launcher |
| `modpack-overlay-fabulously-optimized` | `Fabulously Optimized` | thin overlay over `26.3` |

The `game/assets/virtual/*` directories are intentionally empty. They only make
the legacy `BuildReplacements` choose `virtual/<index>` instead of
`virtual/legacy`. Rust tests do not read these directories.

## Regenerating the golden file

1. Build the launcher: `build_locked.ps1 -Agent lead`.
2. Compile the oracle (from the repository root):

~~~powershell
csc.exe /nologo /target:exe /out:harness/LaunchOracle.exe `
  /r:src/bin/Release/net48/YLMCL.exe `
  /r:System.Core.dll /r:System.Windows.Forms.dll `
  /r:System.Drawing.dll /r:System.Xml.dll `
  harness/LaunchOracle.cs
~~~

3. Run it from a local directory. The workspace is treated as a network
   location by .NET, so `Assembly.LoadFrom` fails with `0x80131515`; copy
   `YLMCL.exe` and `LaunchOracle.exe` to `%TEMP%\ylmcl-oracle` first:

~~~powershell
LaunchOracle.exe <repo>/rust/fixtures/game <repo>/rust/fixtures/home `
  <repo>/rust/fixtures/golden/launch-plans.json
~~~

The oracle normalizes absolute paths to placeholders (`<GAME>`, `<LIBS>`,
`<ROOT>`, `<TEMP>`, `<ASSETS>`, `<CLASSPATH>`) and classpath entries to
`lib:` / `game:` relative paths.

## Running the guardrail

~~~powershell
cd rust
cargo test
~~~

`tests/launch_plan.rs` resolves every scenario with fixed `LaunchOptions` and
compares classpath, JVM args, and game args against the golden file.

[GPUI local-client join](gpui-local-client/README.md) uses original synthetic Java sources, not Minecraft assets, to verify the signed manager and one-shot loopback launch path.
