# GPUI 0.3.15 — Windows native surfaces

Source: gpui-pre 0.3.15 from the crates.io lock used by GPUI Kit 0.12.0.
Original archive checksum:
`933811cd383807da1024c6804f7edc070075d2459c36b2f6981e159f11407086`.
The Apache license, production source, build resources and README are retained.
The packaged demo/test/benchmark targets are not built by YLMCL.

The local additions are a Windows-only typed source, its view, and a thin
Window method reusing GPUI's existing scene surface primitive. The Windows
backend uses the same polychrome pipeline as ordinary images. No unrelated
GPUI behavior is changed. The public upstream discussion to follow for
removing this seam is https://github.com/zed-industries/zed/discussions/64849.

The image-cache extension pairs eviction with non-blocking preload.
`Image::prime_decode` and `Image::with_preview` use the same decoder,
asset id and invalidation subscriptions as ordinary images. The launcher
provides the preview for its two built-in panoramas. No global image
resolution, retry or cache policy is changed.

The YLMCL window can accept a file on any control. The local addition
`App::active_external_paths` in `src/app.rs` borrows only the current
`ExternalPaths` gesture. During capture, the launcher checks modal ownership
and consumes an accepted drop through the existing `stop_active_drag`. It
never caches file paths from an earlier hover. Internal drags keep their
normal hit testing.

Stage 6Z18 transfers a decoded single-frame WebP of at least 1 MiB to
the atlas on first upload if the encoded source is at most half as large.
The decoder cache retains its identity, dimensions, delay and compressed
source. Another device or window can reconstruct pixels on a cache miss.
CPU consumers that request a borrowed buffer retain stable storage. Frames
constructed by the launcher, animations and smaller images keep the ordinary
path. The background editor borrows the frame for filtering. No change to
resolution, texture format, capacity tiers or the atlas eviction schedule.

Anonymous in-memory image elements paint frame zero only. For GIFs and
animated WebPs these consumers decode the first composited frame in a
separate asset slot. Named, animated elements and clipboard reads keep the
full animation. Explicit eviction retires both slots. This avoids retaining
entire animations for static game icons without changing the source file.
The same 1 MiB and 2:1 transfer thresholds now cover PNGs, JPEGs and
single-frame GIF/WebP previews too. An atlas miss reconstructs only that
displayed frame, including EXIF orientation. Multi-frame playback is exempt.
The launcher can budget inactive stills from cached dimensions, without
starting a load or reconstructing pixels. Retiring a still does not evict
its separate animation slot. Inactive stills are passed to the backend
as one batch, with ordinary per-key removal as the platform default.

On Windows a window can also supply a resource creation device for the
native D3D11 surface path. There is no public access to the immediate
context through this method. The default backend response is None.

### HF15 · Peak and resident pixel storage

Static PNG posters with ordinary orientation, non-interlaced 8-bit output
and no animation use [png scanlines](https://docs.rs/png/0.18.1/png/struct.Reader.html#method.next_row).
The filter keeps one row of integer coverage sums and preserves straight
alpha at fractional boundaries. Other inputs use the existing decoder.

Worker-prepared immutable BGRA frames can keep a lossless in-memory
snapshot after the first upload. The trial uses the existing lz4_flex
dependency with 256 KiB blocks and stops at a cumulative ratio above 50%.
An atlas miss restores pixels without reopening a path. Filters can use
a temporary view without pinning the original for the image lifetime.
This trades encoding work on the worker and occasional reconstruction
for lower residency. Unprofitable snapshots retain the original frame.


## Idle scratch storage (HF16)

Window::retire_idle_resources can discard the spare frame while retaining
the last rendered frame, its scene, input handlers and focus. The shared
element and event arenas may release overflow chunks only between scopes,
with no elements left and the allocation cursor back in the first chunk.
Other platforms inherit a no-op native hook.
