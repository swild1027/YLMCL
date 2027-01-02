# Windows presentation dependency

This is the crates.io source of `gpui-pre-windows 0.3.15` (archive SHA-256
`b0613af77cece0b3ed9086a77a4f799010ff9f0ce2be32766e5eea738a7c1858`)
with YLMCL's Windows rendering changes. The Apache-2.0 license travels with the source.
Use the project's lockfile for resolution.

The DirectComposition backend holds swap-chain capacity separately from the
actual client viewport. During a native resize gesture it only grows storage,
with headroom on the axes that need it. The HWND clips the larger backing
surface; layout, rendering and readback still use actual client pixels. After
the gesture a low-priority timer trims to the settled size and presents once,
outside the mouse-up path. A fresh gesture cancels pending reclamation.
Frame size changes can also arrive without a modal sizing loop. For
DirectComposition, a second resize inside the 300 ms quiet period reuses the
same growth policy. A pending trim allows non-blocking Present. If DXGI
reports that the queue is still busy, one low-priority retry per window
submits the latest back buffer. A replacement buffer, device change, minimize
or successful present cancels the pending retry. Outside this short window
presentation is unchanged. The non-composition path uses exact-sized buffers.

At startup the composition chain holds a 1×1 placeholder until Win32 applies
initial placement. Initial size events still drive layout and DPI, but do not
resize that placeholder. A hidden window sizes its surface if it is actually
drawn or read back. Subsequent resize and device recovery use the ordinary
renderer's lifecycle.

The texture atlas sizes independent format pools on demand. A cold shared pool
starts at 512 pixels per side unless the requested tile needs a 1024-pixel page.
Additional shared pages use 1024 pixels per side. A tile larger than a shared
page gets its own exact-size texture without increasing the shared pool's
capacity. Existing atlas keys, pixel formats, sampling and texture release
remain owned by the existing paths.

With test-support, retiring the last tile on a dedicated texture also
submits pending D3D11 work. Hidden replay windows do not present swap chains.
See [the repeated-navigation measurements](../../../docs/research/STAGE3-RESOURCES.md).
Ordinary builds still rely on the normal present path.

When updating the vendor, check the Windows diffs for placement
(`src/window.rs`), surface lifecycle and resize (`src/directx_renderer.rs`,
`src/events.rs`), and atlas allocation (`src/directx_atlas.rs`) against
upstream. Recheck dialogs/windows with normal and hidden placement, and inspect
real composited output at intermediate sizes. A faster implementation that
stretches or freezes the client is not equivalent.

With `test-support`, `src/replay_drop.rs` holds the registered drop target
on its own GUI thread until its window closes. The integration driver can
exercise that same receiver on a hidden replay window with a Shell file
data object. Normal builds do not retain the test reference. No system
clipboard or physical pointer is involved.

Stage 6Z5 uses the upper DirectComposition visual slot inside the GPUI HWND.
This affects client children only. The desktop window keeps its regular Z order.
Rebind the rasterizer before native surfaces and again before the main pass.
Present1 receives a full frame on every path, including retry. The launcher
does not host child controls under the surface. Revisit the slot before
embedding a native child view.

Small size steps reuse the client backing immediately. A growing dimension
gets at most 192 pixels of requested headroom before 64 pixel alignment.
Surplus up to 800,000 pixels survives a brief pause between drags. Larger
reductions keep the original trim delay. Client rendering stays pixel exact.
See [6Z5 validation](../../../docs/research/STAGE6-6Z5.md).

6Z8 validates the pending region before frame callbacks so another invalidation
during rendering survives. A successful compositor wait under one millisecond
gets one bounded retry before local fallback. See [motion measurements](../../../docs/research/STAGE6-6Z8.md).

6Z9 checks for a pending paint after dispatching pointer movement when
the window has not drawn or retried for 12 ms. UpdateWindow consumes
an existing invalidation only. See [input backlog tests](../../../docs/research/STAGE6-6Z9.md).

The launcher opts in to file dialogs in a transient copy of the same
executable. Only IFileOpenDialog and IFileSaveDialog are isolated. The
original owner guard, filters, selection and cancellation contracts remain.
Both ends use private inherited pipes. Closing the window, losing a receiver
or losing the parent cancels the dialog. One idle process can serve another
request for up to 2.5 seconds unless the resource policy requests release.
This bounds the lifetime of in-process Shell extensions after a file pick.
See Microsoft's [Shell extension lifetime notes](https://learn.microsoft.com/en-us/windows/win32/shell/shell-and-managed-code).

The command block can create immutable textures on its decode worker when
the compositor device supports [concurrent resource creation](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ns-d3d11-d3d11_feature_data_threading).
Skip single-threaded or resetting devices. No second device, swap chain,
DXGI operations or immediate-context commands are added to the worker.
The draw path checks device identity and handles replacement as before.

Cold game covers are retired in a single atlas pass. Count a page only
after its last tile goes away. At 16 MiB of retired pages, request one
[DXGI Trim](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_3/nf-dxgi1_3-idxgidevice3-trim)
if available. No draw, glyph upload or scroll event invokes this batch.
[Flush](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-flush)
by itself did not consistently return deferred backing storage in idle
windows. Neither the device context state nor the OS working set is cleared.

### HF14 · Deferred Direct3D retirement

Ordinary atlas removals count whole pages after the final tile disappears.
Native surfaces can report an estimated texture footprint. After a successful
presentation, a net decrease in visible native textures and retired atlas
pages together contribute toward a 2 MiB threshold. This is a scheduling
hint, not a GPU usage counter. A single HWND timer coalesces releases. It
waits for at least 1.8 seconds without a new presentation and defers during
resize, retry and nested draw. Recovery and teardown disarm it.

The idle path unbinds the immediate context, submits pending work, then asks
[DXGI to trim unused buffers](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_3/nf-dxgi1_3-idxgidevice3-trim).
Each draw binds its own pipeline state again. The OS working set is never
purged. Driver retention, continued animation and the cost of rebuilding
temporary buffers on the next frame are platform dependent.

### HF15 · Window backing

The shell uses [D16_UNORM](https://learn.microsoft.com/en-us/windows/win32/api/dxgiformat/ne-dxgiformat-dxgi_format)
for the GPUI layer-order grid. At fewer than 16,384 quads consecutive
values on the power-of-two grid are at least 1/16,384 apart. The device
falls back to D32 if D16 creation fails and promotes before a denser
frame. Native 3D render targets keep their own formats.

After three seconds minimized, a DirectComposition window of at least
one million pixels can retire its large backing. Recheck IsIconic and
exclude reentrant draws. Unbind targets and release views before
[ResizeBuffers](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgiswapchain-resizebuffers).
The 1x1 backing is never intentionally presented. Restore uses the real
client size, including a restore to the previous logical size. A resize
failure takes the existing device recovery path. Buffer count is unchanged.


## Idle presentation (HF16)

The Windows worker now listens to GPUI's frame waker. Inactive windows
with no demand for 300 ms suspend the continuous vblank wait. A request,
activation, size change or gesture unparks the same thread. A 500 ms
fallback covers device loss and virtual desktop changes. A quiet timeout
does not invalidate the surface unless presentability changed or new work
arrived. A concurrent request retains its wake token. Active windows keep
normal pacing.

The last presented color frame belongs to the compositor. The idle hook
drops the cleared-on-every-render depth view only and uses
[DXGI Trim](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_3/nf-dxgi1_3-idxgidevice3-trim).
The next render recreates the view with the actual backing dimensions and
previously supported depth format, retaining dense-frame promotion.
The hook defers to resizing, pending presentations and device recovery.
