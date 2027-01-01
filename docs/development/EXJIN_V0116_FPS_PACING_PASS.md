# v0.1.16: FPS and frame pacing pass (validation branch)

Base: `28fc13d976331f923500d4a8aa8e3f622799b1b8`. Version markers and packaging remain unchanged. Do not publish until compiled and tested with real GPU hardware.

## Independent review
Reviewed the supplied AMER 7.0.4, Suspect 3.3.0, LARP More Better 0.9.1 and Tequila 1.1.0 archives (release documents and relevant generic scheduling/presentation source).
- AMER describes separate runtime choices, 4/6 GB stability improvements and alternate FG paths. Its quoted 30–38 FPS native benchmark is on an RTX 4050 laptop, not an RTX 3050.
- Suspect 3.3.0 describes shader preparation/retention, memory reclamation and FG/VSync feedback, explicitly marking many changes not yet verified in gameplay.
- LARP More Better includes precise waitable timing, worker scheduling, and XeSS integration. Its release material does not establish a hardware-matched performance gain.
- Tequila describes command-list batching, lower CPU recording overhead, high-resolution pacing, cache-aware streaming, and frame-generation pacing. Several of these categories already exist in EXJIN. Separate native modes are not equivalent to switching frame generation off.

No competitor implementation, asset, shader, cache, or engine binary is imported. The changes below only refine existing generic rendering and pacing code on the exact EXJIN baseline.

## Changes
1. **Render worker lock:** The smallest-first fallback formerly searched the entire ready queue for each pending recording after the cheap lightest-job lookup missed. For larger batches, use a bounded-retention, per-thread scratch pointer-to-first-position index; scan pending in unchanged order using unchanged remaining-work weights. This changes selection complexity from potentially O(P×R) to expected O(P+R), with no reordering of submission slots, no stealing with free workers, no dropping work and no altered fence/event semantics. The existing linear path remains for small batches and FIFO. Added a Rust regression covering running minimum, ties, unrelated work, duplicate pending entries, repeated calls and free worker capacity.
2. **Default presentation pacing:** When an effective frame-generation backend owns the flip, suppress only optional adaptive hold/presentation gate in Default as the existing Balanced mode already does. Plain presentation retains existing Default behavior. Native cap, swapchain depth, VSync flags, SDK calls and GPU fences are unchanged. This applies without telemetry or Experimental mode; telemetry-free Adaptive inherits the Default fallback. Added Rust tests for FG present/absent, Reflex combinations and telemetry on/off. Updated UI description.
3. **Presentation path:** Use inline-capacity small vectors for typical overlay planes (overflow retains all planes), and do not prepare the alternate FG backend's overlay list when XeSS is active. Remove debug-only present-ahead mutex bookkeeping from normal non-debug calls; retain debug output when enabled. No visual settings, resolution, shaders, cache identities or actual FG selection are changed.

## Evidence
v0.1.15 export: median native 18.75 FPS and presented 37.1 FPS with XeSS 2x, presentation dominant in 17/24 windows, inline processing in 6/24; invalid GPU timing windows prevent a precise GPU-vs-CPU breakdown. Presentation wait can include driver pacing, so the changes target avoidable overhead rather than assuming all Present time is waste.

- Existing launcher tests: 27 passed.
- Existing Python tests: 8 passed.
- Independently checked 15,000 deterministic randomized selection model cases against the prior fallback with the same queue order/weights, all matched. For a crafted 64-entry pending/65-entry ready case with the minimum absent, 4,160 sequential pointer comparisons vs 129 index insertions/lookups (not comparable CPU timings and not a measured FPS gain).
- git diff --check passed.
- New Rust regressions added but not executed in this partial checkout (no Rust toolchain or full dependency workspace). Windows build and physical RTX 3050 GPU A/B are required before integration.

## Acceptance
Use same game settings, resolution, native cap, GPU and driver; test FG off then preferred XeSS 2x separately with matched cache warmup and route. Confirm actual native FPS, 1% low, p99 frame interval and peak GPU memory, plus unchanged visual correctness. Target native >=20 FPS in representative driving (50 ms mean or faster), meaningful increase in low-percentile FPS, and 40–50 displayed FPS with FG if sustainable; no fixed guarantee. Do not relax qualification if FG, render correctness or memory regresses. Keep subsequent VRAM/RAM and environmental assignments isolated until this pass is understood.
