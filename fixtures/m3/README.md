# M3 samples

Frozen inputs for the M3-0 slice (see `docs/M3-M4-PLAN.md` §4). These files are
real upstream metadata, recorded with their provenance, not documents generated
by this repository. They contain no account data or tokens.

`sources.json` is the machine-readable provenance record; `support-matrix.json`
is the initial M3 matrix and deliberately marks every runtime stage as
unverified. A parsed sample does not mean a version is supported.

## Files

| File | Source | Notes |
| --- | --- | --- |
| `vanilla-1.8.9.json` | `piston-meta` 1.8.9 | legacy `minecraftArguments`, asset index `1.8`, Java 8 |
| `vanilla-1.20.1.json` | `piston-meta` 1.20.1 | `arguments` object, asset index `5`, Java 17 |
| `vanilla-1.21.1.json` | `piston-meta` 1.21.1 | `arguments` object, asset index `17`, Java 21 |
| `fabric-1.20.1-loader-0.20.1.json` | `meta.fabricmc.net` loader profile | `inheritsFrom: 1.20.1`, loader 0.20.1 (fixed) |

The official manifest entry SHA-1 and the stored file SHA-256 are in
`sources.json`. Asset indexes and jars are not stored here: install downloads
them through the existing orchestrator; M3-0 only freezes the version documents.

## Offline reproduction

`crates/ylmcl-core/tests/m3_samples.rs` loads these files and uses only public
core interfaces:

- `VersionGraph` + `resolve_install_plan` for each vanilla sample;
- the same path for the Fabric profile, once with and once without its parent.

The test proves the metadata facts this slice relies on (game id, main class,
Java major, asset index id, loader detection, inherited jar id) and shows where
the current flow stops:

- vanilla documents are standalone and plan without a network request;
- the Fabric profile alone fails as `UnknownVersion("1.20.1")` because `core`
  must not invent a parent; with the parent inserted the standard merge
  inherits the main class, Java 17 and the 1.20.1 client jar;
- with `ChecksumPolicy::AllowMavenSidecar`, both loader-owned artifacts
  (`fabric-loader` and `intermediary`) get a Maven sidecar as their declared
  checksum source; `RequireDeclared` still refuses to invent one;
- the merged document written by the installer is what the launch path reads:
  the test resolves a launch plan from it and compares main class, Java, jar id,
  asset index and game arguments with the install plan;
- the app now fetches the declared parent chain with a 16-document bound,
  cycle detection and cancellation between requests;
- the Fabric profile is fetched by `crates/ylmcl-app/src/source.rs`, the single
  source adapter: it selects the official manifest or the fixed Fabric meta
  profile, keeps the parent chain bounded, and hands install the checksum
  policy and loader selection instead of hard-coding them in the pipeline;
- an instance created with `--loader fabric:0.20.1` persists both the `game`
  and `fabric` components plus the `fabric-meta` source record; the committed
  marker id (`fabric-loader-0.20.1-1.20.1`) is what launch reads, not the base
  version name.

M3-0 froze these samples without production changes; M3-1 added the bounded
parent fetch and the loader sidecar rule; M3-3 added the source adapter, the
loader-component request, and the marker-derived runtime version. The
support matrix still records launch/management as unverified: this slice proves
metadata, plan and real install, not a playable world.

## Regenerating

Re-fetch the same source URLs, then update `sources.json` digest, byte count and
`fetched_at`. Do not let the current implementation regenerate a "golden" copy
of these samples: provenance comes from upstream, not from this repository.
