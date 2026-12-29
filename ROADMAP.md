# EXJIN Roadmap

Windows-first; Linux is a secondary experimental target. This roadmap separates published binary features, open issues and planned work. Dates and performance gains are not promised.

## Delivered in the v0.1.10 beta candidate
- Control Center advisor, validator, telemetry, cache tools, diagnostic export, local mod import and update information.
- Opt-in runtime diagnostics, adaptive reserve admission and policy foundations; preserve console defaults and compatible caches.
- Improved checksum/redirect safeguards and explicit consent for NVIDIA profile writes.
- Four successful automated validation jobs; verified Windows assets and original replacement shader bytes.
- Initial owner physical playtest: RTX 3050 Laptop 6 GB at 1080p, full textures, DLSS Performance and XeSS 2×; improved visuals, playable performance and no noticeable lag in latest feedback. [Recorded settings and results](README.md#physical-gameplay-test--29-december-2026).

## Immediate priorities
- Publish the exact corresponding v0.1.10 source (including build and shader inputs), reconcile the mismatching public tag without rewriting history silently, and verify source-to-binary provenance. The existing public source is v0.1.9.
- Extend the initial physical playtest to controlled comparisons and additional GPUs using matched routes, warm-cache restarts, native FPS and frame-time tails, VRAM/RAM headroom and independent still/motion visual checks.
- Investigate the reproducible WARP software-rendering access violation separately from physical GPU behavior.
- Investigate long driving stalls, deferred command-list waits, streaming and texture flicker without sacrificing foreground quality. Promote policy modules only with evidence; default to Off.
- Verify Control Center layout, update/rollback, cache protection and local mod import end to end. Stable updater excludes pre-releases; a real opt-in beta channel and curated PortWatch integration remain future work.

## Longer-term
- Broader NVIDIA, AMD and Intel hardware coverage (including lower VRAM); equivalent Linux physical gameplay testing.
- Improve diagnostics, settings readback, accessibility and localization with reproducible acceptance tests.
- Stable release only after visual, performance, installation, rollback and cache qualification. No fixed schedule.

See [testing](docs/development/testing.md), [performance](docs/development/performance.md) and [shader cache](docs/development/shader-cache.md).
