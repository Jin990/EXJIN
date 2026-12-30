# EXJIN Roadmap

Windows-first; Linux is a secondary experimental target. This roadmap separates published binary features, open issues and planned work. Dates and performance gains are not promised.

## Current v0.1.12 and next three updates

- v0.1.12 revised candidate passed consolidated validation and owner gameplay testing; see [results and provenance](README.md#v0112--runtime--reliability-update).
- v0.1.13: native FPS, frame pacing, RAM/VRAM, shader/pipeline lifetime and streaming efficiency; local mod manager without PortWatch API dependency.
- v0.1.14: distant rendering, exposure, glare and particle correctness; weather/time controls only through verified authorized interfaces.
- v0.2.0: coordinated adaptive resource management, hardware-aware optimization and broader validation.
- Multiplayer is deferred. No performance guarantees or unsupported settings.

## Historical v0.1.11 Beta
- Direct/deferred/auto gameplay comparison controls and measured-only streaming, geometry and demand-PSO diagnostics; direct default is pending matched hardware qualification.
- Control Center, update modal and mip-bias reset repairs; experimental priority/recovery policies remain partially unconnected.
- Four hosted jobs passed; 559 launcher UI tests and 184 packaged/installed shader bytes verified. Published installer, portable ZIP and checksum match the build. [Release notes and owner diagnostics](README.md#v0111-beta--frame-pacing--streaming-reliability).

## Delivered in the v0.1.10 beta candidate
- Control Center advisor, validator, telemetry, cache tools, diagnostic export, local mod import and update information.
- Opt-in runtime diagnostics, adaptive reserve admission and policy foundations; preserve console defaults and compatible caches.
- Improved checksum/redirect safeguards and explicit consent for NVIDIA profile writes.
- Four successful automated validation jobs; verified Windows assets and original replacement shader bytes.
- Initial owner physical playtest: RTX 3050 Laptop 6 GB at 1080p, full textures, DLSS Performance and XeSS 2×; improved visuals, playable performance and no noticeable lag in latest feedback. [Recorded settings and results](README.md#physical-gameplay-test--29-december-2026).

## Immediate priorities
- Make the exact corresponding v0.1.10, v0.1.11 and v0.1.12 source (including build and shader inputs) available, reconcile mismatching public tags without rewriting history silently, and verify source-to-binary provenance promptly for both already distributed betas. The existing public source is v0.1.9.
- Extend the initial physical playtest to controlled comparisons and additional GPUs using matched routes, warm-cache restarts, native FPS and frame-time tails, VRAM/RAM headroom and independent still/motion visual checks.
- Investigate the reproducible WARP software-rendering access violation separately from physical GPU behavior.
- Compare Direct versus Deferred/Auto on matched routes; investigate long frames (up to 1,257.5 ms in the diagnostic), low RAM headroom (457 MiB minimum), distant road/foliage rendering, streaming, glare and texture flicker without sacrificing foreground quality. Promote policy modules only with evidence; default to Off.
- Verify Control Center layout, update/rollback, cache protection and local mod import end to end. Stable updater excludes pre-releases; a real opt-in beta channel remains future work; local mod imports replace planned PortWatch integration.

## Longer-term
- Broader NVIDIA, AMD and Intel hardware coverage (including lower VRAM); equivalent Linux physical gameplay testing.
- Improve diagnostics, settings readback, accessibility and localization with reproducible acceptance tests.
- Stable release only after visual, performance, installation, rollback and cache qualification. No fixed schedule.

See [testing](docs/development/testing.md), [performance](docs/development/performance.md) and [shader cache](docs/development/shader-cache.md).
