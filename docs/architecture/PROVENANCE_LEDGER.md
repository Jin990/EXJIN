# EXJIN v0.1.14 — Architecture Provenance & Originality Ledger

- **Branch:** `exjin-v0.1.14-mk-runtime`
- **Base commit (v0.1.13 integration, CI run `52768266887` green):** `a7d65c217ed160aeb4b1eebd44da515a46cb2a9f`
- **Prior v0.1.14 commit:** `8164eb694ad120fd42035af4ec34c152f27b1637`
- **License:** `GPL-3.0-or-later` (upstream notices and attributions preserved intact)

## Classification Key

- `I` — Inherited unmodified from VODKA v0.9.2 / prior ports
- `M` — Inherited with EXJIN modifications / wiring
- `T` — Third-party dependency / vendored library
- `O-A` — EXJIN-authored advisory / telemetry / unconnected helper
- `O-R` — EXJIN-authored active runtime replacement with live consumer + regression tests

## Runtime Subsystem Ownership (Before vs After v0.1.14)

| Subsystem | Before (`a7d65c2`) | After v0.1.14 | Live Runtime Consumer(s) | Design Basis & Notes |
|---|---|---|---|---|
| Presentation / Limiter Ownership (`exjin::pacing`) | `O-A` / partial (`allow_present_gate` stayed on under FG/Reflex) | **`O-R`** (opt-in modes: `Balanced`, `LowLatency`, `Adaptive`; `Default` verbatim incl. `skip_drain_flips` off) | `frame.rs`, `host.rs` (`skip_drain_flips` + `resolve_pacing_controls`), `exjin.rs` (`FlowScheduler` -> `update_adaptive_hold`) | Explicit `LimiterOwner` state machine eliminating redundant gate & `WaitForVBlank` `drain_flips` waits behind XeSS FG / Reflex on non-default modes only; live `FlowScheduler` EWMA + bounded MAD spike hysteresis feeds adaptive recovery hold without artificial FPS caps |
| DirectStorage Queue Policy (`exjin::stream`) | `O-A` (unwired planner) | **`O-R`** (opt-in `EXJIN_STREAM_POLICY=deadline`; default `baseline`) | `crates/larp-hle/src/modules/dstorage.rs` (`Lanes::start_read`) | Bounded 4:1 fairness (`select_lane_tier`, `MAX_RT_BEFORE_AGED = 4`, `Lanes::rt_streak`) between class-3 realtime and aged non-realtime (`class < 3`) fronts using monotonic `Instant::now()`; strict 16-slot class-3 FIFO realtime ring untouched |
| VRAM/RAM Memory Governor (`exjin::memory_policy`) | `O-A` / experimental (fed title pool instead of DXGI `LOCAL`) | **`O-R`** (experimental `EXJIN_MODE=experimental`) | `exjin.rs` Pulse loop -> `heaps.rs`, `mips::trim_read_pool_count()`; `cardmem.rs` -> `reserve.rs` | `step_with_optional_vram(..., false)` preserves unknown DXGI `None` (never fakes `0`), keeps VRAM state/recovery untouched on missing DXGI data, uses full Pulse window `elapsed_ms`, avoids choking streaming below `Critical`, and prevents automatic quality degradation; 6x4 GPUxRAM matrix + sustained unknown-VRAM recovery tested |
| GPU Execution Timing (`exjin::cadence` + `cardzones.rs`) | `O-A` / `M` (landing-time frame tags caused ~42–51% coverage) | **`O-R`** (telemetry) | `cardzones.rs` -> `DoubleBufferedSpanQueue` -> `exjin.rs` | Recording-time frame capture on `Marks`, strict `[window_start_frame, window_end_frame]` alignment check, `out_of_window_spans`, `gpu_exec_incomplete` enforcement, `overflow` vs `contention` vs `skipped_lists` split |
| XeSS FG `PresentStatus` Telemetry (`xefg.rs` + `exjin.rs`) | `I` (`generated_fps`/`displayed_fps` hardcoded `None`) | **`M` + `O-R`** (telemetry) | `xefg.rs` -> `XefgWindowAccum` -> `exjin.rs` Pulse loop | Coherent non-blocking `Mutex::try_lock()` drain with `WIN_TELEMETRY_DROPS` contention counter (`xefg_telemetry_drops`); tracks `invalid_status` on `frames_presented == 0` (never fabricates min count `1`) |
| Telemetry Contract (`exjin::schema`) | `O-R` (v1 baseline) | **`O-R`** (v1 extended, 100% backward compatible) | `exjin.rs` -> FK launcher parser | Explicit `title_pool_*`, `adapter_vram_*`, honest `Option<bool>` `phase` (game pause `None` -> `"unknown"`, never hardcoded `false`), `flow_deadline_ms`, `flow_spike_active`, `flow_owner`, `presented_fps`, `xefg_*` incl. `xefg_telemetry_drops`, `stream_*`, `gpu_exec_out_of_window_spans`; legacy keys untouched |
| Shader / Pipeline Cache (`shader_cache.rs`, `pipeline/*`, `shader_replace.rs`) | `I` / `M` (v0.7.2 pinned) | `I` / `M` (**unchanged**) | `larp-gpu` cache pipeline | Zero bytes modified vs `f18550a`; `v072_cache_compat.rs` reads all 8 files |
| Lighting / Glare Controls (P5) | None | **Blocked** (no authorized runtime intensity consumer) | — | `lens_flares_screen_res_div_exponent` (`0x568`) is resolution-only; not relabeled |
| Weather / Time Presets (P6) | `I` (`apps/larp/src/weather.rs` seasonal bugfix only) | **Blocked** for arbitrary weather/time presets | — | No authorized preset override API or embedded weather hashes; mission/save clock integrity preserved |

## Attribution & Originality Verification

- No code was copied, cherry-picked, merged, or transplanted from competing ports during v0.1.14.
- All v0.1.14 runtime modules (`FlowScheduler`, `LimiterOwner`, `StreamPolicyMode`, `deadline_age_escalated`, `step_governor`, `XefgWindowAccum`, aligned `DoubleBufferedSpanQueue`, `classify_session_phase`) were authored independently from EXJIN diagnostics, documented D3D12/DXGI/DirectStorage APIs, and standard queuing/control-loop principles.
- Existing upstream attribution markers across the 146 inherited/modified files remain preserved untouched.
- Pinned v0.7.2 cache files (`shader_cache.rs`, `shader_replace.rs`, `pipeline/{manifest,blobs,created,samplers,make,host}.rs`, `crates/larp-shader/`, `apps/larp/build.rs`) remain 0-byte diff vs `f18550a326ae7c679cc79ef493ec73c1160c42b7`.
- `vodka-v0.9.2-original` snapshot is not checked out locally; full file-by-file upstream diff remains pending if fetched later.

## AI Disclosure
Implementation: Unknown model via Antigravity
