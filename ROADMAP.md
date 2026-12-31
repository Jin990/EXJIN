# EXJIN Roadmap

Windows-first; Linux is a secondary experimental target. This roadmap separates published binary features, open issues and planned work. Dates and performance gains are not promised.

## Current release and development priorities

- v0.1.14: [current published Windows beta](https://github.com/Jin990/EXJIN/releases/tag/v0.1.14); matching source tag and all three asset digests verified. See [build and owner results](README.md#v0114-beta--frame-pacing-streaming--advanced-settings). All four validation jobs passed; advanced test settings and opt-in pacing/streaming/memory controls are implemented, with remaining hardware issues.
- v0.1.13: previous performance and memory beta; exact source tag reconciliation remains pending.
- Next two to three updates: prioritize higher native FPS, lower real frame-time tails, reduced VRAM/RAM pressure, streaming and cache lifetime, and stable visual quality. Investigate present/FG inputs, dropped GPU timing spans, distant vegetation, glare and texture quality with controlled tests.
- Expand hardware-aware optimization to 4, 6, 8 GB and higher VRAM only with evidence. Windows first; Linux secondary.
- Gameplay mod management, weather/time features and multiplayer are deferred until core stability improves. Do not promise unsupported controls or fixed performance gains.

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
- Make the exact corresponding v0.1.10–v0.1.13 source (including build and shader inputs) available, reconcile mismatching public tags without rewriting history silently, and verify source-to-binary provenance promptly for the distributed betas. Default main retains v0.1.9 runtime; the exact v0.1.14 source is already public on the recovery branch.
- Extend the initial physical playtest to controlled comparisons and additional GPUs using matched routes, warm-cache restarts, native FPS and frame-time tails, VRAM/RAM headroom and independent still/motion visual checks.
- Investigate the reproducible WARP software-rendering access violation separately from physical GPU behavior.
- Compare Direct versus Deferred/Auto on matched routes; investigate long frames (up to 1,257.5 ms in the diagnostic), low RAM headroom (457 MiB minimum), distant road/foliage rendering, streaming, glare and texture flicker without sacrificing foreground quality. Promote policy modules only with evidence; default to Off.
- Verify Control Center layout, update/rollback, cache protection and local mod import end to end. Stable updater excludes pre-releases; a real opt-in beta channel remains future work; local mod imports replace planned PortWatch integration; defer gameplay mod expansion.

## Longer-term
- Broader NVIDIA, AMD and Intel hardware coverage (including lower VRAM); equivalent Linux physical gameplay testing.
- Improve diagnostics, settings readback, accessibility and localization with reproducible acceptance tests.
- Stable release only after visual, performance, installation, rollback and cache qualification. No fixed schedule.

See [testing](docs/development/testing.md), [performance](docs/development/performance.md) and [shader cache](docs/development/shader-cache.md).
