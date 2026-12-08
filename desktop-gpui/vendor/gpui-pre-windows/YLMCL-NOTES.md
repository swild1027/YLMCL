# Windows presentation dependency

This is the crates.io source of `gpui-pre-windows 0.3.15` (archive SHA-256
`b0613af77cece0b3ed9086a77a4f799010ff9f0ce2be32766e5eea738a7c1858`)
with YLMCL's live-resize change. The Apache-2.0 license travels with the source.
Use the project's lockfile for resolution.

The DirectComposition backend holds swap-chain capacity separately from the
actual client viewport. During a native resize gesture it only grows storage,
with headroom on the axes that need it. The HWND clips the larger backing
surface; layout, rendering and readback still use actual client pixels. After
the gesture a low-priority timer trims to the settled size and presents once,
outside the mouse-up path. A fresh gesture cancels pending reclamation.
The non-composition path still uses exact-sized buffers.

Upstream synchronization: rebase only the changes in `src/events.rs` and
`src/directx_renderer.rs` when upgrading this dependency; remove this override
once the upstream Windows backend provides equivalent live resize behavior.
Recheck real composited output at intermediate sizes as well as the resize
trace. A faster implementation that stretches or freezes the client is not
equivalent.
