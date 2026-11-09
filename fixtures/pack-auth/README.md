# Pack auth local ZIP fixtures

Baseline `010cadddb5006fc21834900da9008fe7973c5bdb` (`feat(modpack): identify local CurseForge client archives`). These inputs verify the local client ZIP path added by that commit; they do not claim online dependency resolution or a playable install.

## Environment

- Windows x64, CLI built from this worktree with `--locked`.
- `YLMCL_CURSEFORGE_API_KEY` is **not** set. The public-pack required-dependency path was therefore not exercised; this run only covers the minimal local ZIP path, which declares no files and never constructs the CurseForge client.
- No `crates/` or `frontend/` implementation was changed for this check.

## Files

| File | Bytes | SHA-256 | Entries |
| --- | --- | --- | --- |
| `curseforge-minimal.zip` | 618 | `a39faaa885aa018d9711740fe22c3fe0dbafc4b3b684d410e3ba8e8d985da949` | `manifest.json`, `modlist.html`, `overrides/config/example.txt` |
| `no-manifest.zip` | 338 | `568ce338b9fa025c41a5f7b7cd7dd22f1f688c197b2214f00c44daf57831d7f4` | `README.txt`, `overrides/config/example.txt` |

Both archives are synthetic, created with fixed entry timestamps (`2026-11-08T00:00:00+08:00`). They contain no account data, tokens, keys or upstream binaries.

### `curseforge-minimal.zip` manifest

```json
{
  "manifestType": "minecraftModpack",
  "manifestVersion": 1,
  "name": "YLMCL Minimal CurseForge Client",
  "version": "1.0.0",
  "author": "ylmcl-fixture",
  "minecraft": {
    "version": "1.20.1",
    "modLoaders": [
      { "id": "forge-1.20.1-47.4.0", "primary": true }
    ]
  },
  "files": [],
  "overrides": "overrides"
}
```

`files: []` is intentional: `curseforge::pack::prepare` resolves required entries lazily, so this fixture proves the local manifest/overrides path without an API key or network access. The `overrides/config/example.txt` content is `fixture user data` plus a newline.

`no-manifest.zip` contains neither `manifest.json` nor `modrinth.index.json`; it exercises the local archive recognition error branch.

## Build

The direct `target/` build on this host failed in `proc-macro2`'s build script while cleaning its probe directory (`os error 145`). A fresh target directory avoids the host artifact lock; this is an environment workaround, not a product failure.

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP 'ylmcl-pack-auth-target'
cargo build --locked -p ylmcl-cli
$bin = Join-Path $env:CARGO_TARGET_DIR 'debug\ylmcl-cli.exe'
```

## Verification commands and observed results

Data directory: a disposable `target/pack-auth-e2e/data` under this worktree.

```powershell
$data = Join-Path (Get-Location) 'target\pack-auth-e2e\data'
New-Item -ItemType Directory -Force $data | Out-Null

# 1. Minimal CurseForge client ZIP
& $bin instance import --data-dir $data `
  --file (Resolve-Path 'fixtures\pack-auth\curseforge-minimal.zip').Path `
  --name 'Pack Auth Minimal' --json
# exit 0

# 2. Read back the instance registry
& $bin instance list --data-dir $data --json
# exit 0

# 3. Archive with neither manifest
& $bin instance import --data-dir $data `
  --file (Resolve-Path 'fixtures\pack-auth\no-manifest.zip').Path `
  --name 'Pack Auth No Manifest' --json
# exit 2

# 4. The failed import must not add an instance
& $bin instance list --data-dir $data --json
# exit 0
```

Observed on 2026-11-08:

- **Minimal ZIP import succeeded** (`exit 0`). The response contained `game` version `1.20.1`, `forge` version `47.4.0` (source `curseforge`), `source.kind: local`, `source.adapter: curseforge-pack-v1`, `managed_files: 0`, `overrides: 1`, `installed: false`.
- **Overrides copied as user data**: the imported game directory contains `config/example.txt` with the fixture content above.
- **Registry read-back** listed exactly one instance, `Pack Auth Minimal`, with the same components and source.
- **No-manifest ZIP was rejected** (`exit 2`, `invalid_argument`): `找不到 Modrinth 或 CurseForge 客户端清单，请选择对应的客户端整合包。`
- **No instance was created by the failed import**: the second registry read still listed exactly one instance.

## Not verified

`ftb-additions-client.toml` is the small public config file referenced by the
[FTB 125 / 12575 manifest](https://api.feed-the-beast.com/v1/modpacks/public/modpack/125/12575),
downloaded from its [content-addressed source](https://files.feed-the-beast.com/blob/f0/f0524d7b6e4a8d97b50aacb7461f02104e35c58c3711f30ee6a3caaf831a7055.toml).
The API's declared CurseForge fingerprint is `3334605560`; this provides an
independent Murmur2 vector including whitespace normalization. It is test data,
not evidence that the complete FTB pack was installed or entered a world.

- Public CurseForge pack required-dependency resolution (`YLMCL_CURSEFORGE_API_KEY` absent).
- Normal install job, Forge installer, launch, world entry and GUI import.
- Large upstream packs; only the frozen minimal archives were used.
