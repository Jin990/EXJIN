# EXJIN v0.1.16 frame-drop and layout hardening

Parent: `8508efbfa0d535c2a646ba7d3a6e5cf358267efb`.

## Actual defects corrected

- Default frame pacing previously reported Reflex as limiter owner but still
  enabled the optional blocking-flip hold and gate. When the caller reports
  an actually active Reflex limiter, yield both optional controls (as already
  done in Balanced). Effective FG has precedence. The title FPS cap, explicit
  swap-chain buffers, GPU fences, and flip-drain policy remain unchanged.
  Telemetry-disabled Adaptive inherits this corrected Default.
- F9 snapshot handoff no longer waits for a busy sampling/publishing worker.
  Drop only a refresh, not collected frame intervals; the following snapshot
  includes the missed interval. If sampler worker creation fails, publish
  only compact title-rate data, not expensive process, GPU memory, advisor
  and pipeline queries on the present thread. Bound history at 60,000 native
  intervals; reject invalid intervals and reset obsolete history in constant
  time after a single stall spanning a window.
- Periodic upload spare trimming no longer waits behind a concurrent heap
  allocation on the presentation thread. Existing memory-pressure admission
  limits apply immediately and the trim retries on the next tick. No live
  resources are released, and required allocations/fences are not changed.
- F10 tabs retain ordinary label spacing when it fits; when crowded, distribute
  the remaining width proportionally to label lengths and fit the text.
  Rendering and pointer targets both use the same rectangles.
- The Signature dashboard now responds to actual content width after the
  sidebar expands, not just the window width. Stack cards and hardware when
  needed without changing settings handlers or adding expensive blur.

## Evidence and qualification

The supplied v0.1.15 diagnostic export contains 24 recent windows; median
native FPS 18.75, median p99 interval 74.8 ms, max interval 145.9 ms, median
presentation component 20.92 ms, max 42.98 ms, median inline recording
7.855 ms, available RAM as low as 573 MiB, adapter VRAM as high as 5269 MiB.
GPU instrumentation was incomplete; presentation time includes legitimate
driver pacing. Neither the overlay lock nor the Reflex conflict is established
as the sole cause of those recorded drops.

33 launcher tests + 8 Python tests passed. Diff check passed. Added Rust
regressions for contended snapshot publication, bounded sample retention,
invalid intervals, compact fallback, actual limiter combinations, and crowded
tabs. No Rust/Windows compiler or working Chromium executable in this partial
checkout; no gameplay benchmark was run.

No shader, texture, game content, new title-specific offset, or competitor
implementation was imported. Scene bloom intensity, road artifacts, visible
fog/rain/clouds and accurate world-clock appearance cannot be certified by
these fixes. No claim of a fixed minimum FPS or maximum VRAM until physical
hardware validation. Version and workflow remain unchanged.
