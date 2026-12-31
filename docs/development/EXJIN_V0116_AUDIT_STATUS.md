# EXJIN v0.1.16 development audit — not a release

Baseline: v0.1.15 candidate `5691d4ab9523407fd2187bd16a86e66b74af6109`.
First integrated audit: `ed09b80f47eb72408fab0fe2dd622d793cf0a006`.
Version markers intentionally remain 0.1.15 until release qualification.

## Runtime scope
- Coherent setting acknowledgment map and sequence; retain the last coherent snapshot on try-lock contention.
- Reject overflowed, out-of-window or untagged aligned GPU timing windows without sorting their raw intervals; keep diagnostic counters.
- The first audit gated purely predicted pipeline retention only under experimental policy, preserving required pipeline paths.
- Ordinary telemetry captures now rate-limit repetitive moderate hitch warning lines (one per second), retaining aggregate count/max on the next warning; severe hitches and explicit detail captures remain verbose. Pulse frame collection is unchanged.
- Optional predicted resource retention now pauses at 94% of effective local budget or below 256 MiB headroom, resuming only after two consecutive observed calm windows (at most 88% usage and at least 512 MiB headroom). Missing readings cannot resume a previously paused policy. Actual application remains restricted to Experimental mode; Off/Observe authority is unchanged. Tighter idle upload spare guidance below the RAM/commit floors applies only through existing experimental consumers.
- Detailed GPU execution timestamp instrumentation is now explicit opt-in, with runtime, Rust launcher persistence, and TypeScript defaults aligned. Existing explicitly saved On remains On; ordinary FPS/frame time/memory telemetry does not require GPU timestamps. The v0.1.15 export reported peak 23,552 dropped timestamp spans, 5,269 MiB local usage vs 5,233 MiB budget and 573 MiB minimum available RAM. The new settings reduce instrumentation work, not proven gameplay frame times.
- No source code was imported from other ports. No shader or cache identities changed.

## Launcher scope
- Consistent acknowledgment aliases and verified numeric scale/density conversion.
- Same-sequence acknowledgment selection prefers a populated snapshot; a newer empty snapshot remains unknown.
- Suppress invalid GPU execution timing; report independent memory pressure and recommend a matched run with timestamps off where capture overflow is present.
- Do not promote unverified settings to applied/effective. Weather, time and lighting visual behavior remains unqualified; clarify the lighting-clock hold is not a world pause, and warn that environment acknowledgments alone do not prove visual effects.

- Pause periodic launcher settings I/O and timer-driven UI painting when the window is backgrounded/minimized; refresh once on return and coalesce simultaneous automatic refreshes. Explicit reloads, process status events and log ingestion remain available. Reject late settings reads when directory, request generation or pending-save state changed. No game renderer changes or claimed GPU FPS delta from this launcher optimization.

- Long-running launcher log ingestion uses circular storage instead of shifting up to 8,000 entries repeatedly. UI history keeps at most 8,000 lines and 2,000,000 text code units, evicting oldest entries sooner during unusually large bursts. Disk logging is unchanged. Synthetic local Node test of 150,000 entries in 25,000 batches (five runs after warm-up) measured median 26.2 ms before and 4.66 ms after for buffer processing alone; timings are not game FPS measurements.

- Corrected Advanced Test Settings and Advisor save routing: the Tauri save command requires dataDir and changes, not a config object. Both now use the normal serialized title-settings writer, preserving profile and default-removal semantics. Block advanced preference edits until initial load and during a write; refresh actual preferences when opening Validator/Advisor. Decimal custom-hour input and three-place launcher environment serialization avoid false rounding to 24:00. These are launcher persistence/transport fixes, not confirmation of visual game-world effects. A failed combined default reset can still leave one store changed; the UI reports failure.

- Opt-in real-FPS profiles in Control Center / Hardware Advisor use existing supported resolution, upscaling and explicit frame-generation controls. On a 1920×1080 16:9 output they can reduce requested output pixel count by 24.9% (1664×936) or 55.6% (1280×720), not a measured FPS gain. The 720p profile can reduce explicit population/draw settings without overriding existing lower values or non-default advanced LOD controls. The 4/6 GB Advisor recommendations preserve lower explicit population settings. Legacy graphics presets remain unchanged. Lower resolution reduces image detail. No new graphics backend or shaders.

## Local evidence
- Existing v0.1.15 regression suite: 6 passed.
- v0.1.16 readback regression suite: 8 passed.
- Foreground refresh scheduling and stale read regressions: 3 passed.
- Circular UI log retention tests: 3 passed.
- Advanced settings persistence contract, advertised preference roundtrips and decimal hour regressions: 3 passed.
- Real-FPS profile and low-density Advisor regressions: 4 passed.
- Diagnostic comparison tool: 8 Python unit tests passed. Distinct sessions and verified effective frame-generation state are mandatory; generated/displayed FPS is separate from native FPS.
- Candidate version/source parity script passed against existing v0.1.15 snapshot: 262 schema keys, 185 F10 rows, 147 profile keys.
- Full Rust compile (including added hysteresis and preference tests), TypeScript production build, Windows packaging and physical GPU gameplay tests are **not executed** in the partial workspace.
- The current reports have different settings/runtime preferences and no controlled matched route; they cannot qualify a performance improvement.

`scripts/exjin-compare-diagnostics.py BASELINE.json CANDIDATE.json --same-route`
compares matched capture windows and returns 0 for captured targets met, 1 for targets missed, 2 for insufficient/incomparable evidence. Only use --same-route if actual conditions are matched. It reports window averages, not an instantaneous FPS floor. Required p99 and 1% low measurements must be present; invalid physical values fail closed. Secondary comparison tolerances are 5% (at least 1 ms) for median mean and worst-window p99 frame time, 5% (at least 0.5 FPS) for lowest-window 1% low, 128 MiB for sampled peak VRAM, and 256 MiB for minimum available RAM. Absolute thresholds remain strict and are evaluated without rounding. This is not a substitute for a hardware test or release certification.

## Preflight preparation
Manual dispatch has a new optional `preflight_only=true` input. It runs the inexpensive offline and launcher policy job, including the comparison-tool tests; runtime packaging, native build, portable build and draft release jobs are skipped. This mode does not certify the runtime. Keep release flags false.

## Before release
Run full pinned dependency builds and unit tests, then one consolidated validation workflow, then test hardware at matched settings including FG off and separately on. Verify storage/streaming, visual settings, weather and lighting on authorized runtime interfaces. Do not claim improvement, visual controls, separate Native backend support or stability without measured proof.
