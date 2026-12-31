# EXJIN v0.1.15 — Targeted Lighting Diagnostics & Benchmark Guide

## 1. Bounded, Targeted Shader Diagnostic Capture
Never dump every translated shader container to disk. Only capture the exact target passes needed to author DXC/dxil-validated optional variants for `crates/larp-gpu/src/exjin/lighting_variant.rs`:

| Control | Target Pass / Filter | Hard Cap | Disk Budget |
|---|---|---|---|
| `bloom_intensity` | Bloom bright-pass / downsample / upsample (`*Bloom*`, `*BrightPass*`) | Max 6 containers | <= 2 MiB |
| `glare_intensity` | Glare / streak / specular flare passes (`*Glare*`, `*Streak*`) | Max 4 containers | <= 2 MiB |
| `lens_flare_intensity` | Lens flare intensity passes (`*LensFlare*`) — **not** `lens_flares_screen_res_div_exponent` | Max 4 containers | <= 2 MiB |
| `light_scattering_intensity` | Atmospheric scattering (`*InScattering*`, `*GodRay*`, `*LightShaft*`) | Max 4 containers | <= 2 MiB |
| `volumetric_fog_intensity` | Volumetric fog raymarch/composite (`*Volumetric*Fog*`, `*Froxel*`) | Max 4 containers | <= 2 MiB |

### Capture Rules
1. Only enable targeted capture on a dedicated test run with a clean capture folder (`EXJIN_CAPTURE_DIR` or manual copy).
2. Enforce a total hard limit of **22 shader containers / 10 MiB** — abort capture once reached.
3. Record exact BLAKE3 container hashes, `VODKA_BUILD_ID`, console profile (`series-s` / `series-x`), resolution, and weather/time (`env_weather`, `env_time_mode`).
4. Validate candidate HLSL edits strictly on Windows with `scripts/validate-exjin-lighting-shaders.ps1` using the pinned DXC and `dxil.dll`. Keep `v0.7.2` `shaders/replace/**` and default `1.0` cache keys untouched.

## 2. Targeted Visual & Performance Diagnostics Matrix
| Symptom | What to Capture | Relevant Counters / Settings |
|---|---|---|
| **Road texture artifacts** | Close-up + moving straight road screenshot (Series S, 1080p, DLSS Performance) | Check `launch.mipBias` (`null` = auto), `manual_mip_bias`, `anisotropic_filtering`, `texture_sharpness` |
| **Excessive sunset brightness** | Static capture at `env_weather=clear`, `env_time_mode=sunset`, `env_time_freeze=1` | Record `hdr`, `hdr_brightness`, `gamma`, `exposure`, and bloom/glare container hashes |
| **Headlight glare** | Night street with oncoming traffic (`env_time_mode=night`, `env_time_freeze=1`) | Distinguish `lens_flares_screen_res_div_exponent` (resolution shift) from flare intensity |
| **Light beams / atmospheric scattering** | Low-angle sun through trees (`env_weather=fog` / `clear`, `env_time_mode=morning`) | Check `heat_haze` (skip only) vs `volumetrics_quality` and scattering container hashes |
| **Distant trees & delayed rendering** | Fast driving straight corridor, 300-frame disjoint window | Check `draw_scale`, explicit `lod_scale`/`grass_lod` overrides, `stream_read_avg_ms`, `stream_q_oldest_ms`, `stream_late_resources`, `stream_missing_resources` |
| **Rain, fog & particle defects** | `env_weather=rain` and `env_weather=storm` with `LARP_WEATHER_FIX=1` | Check `rain_fix` ack (`unsupported` if hook absent), `particle_quality`, `volumetrics_quality` |
| **Presentation waits & FG/Reflex overhead** | FG **Off** baseline vs FG **2x** matched run | Compare `native_fps`, `present_ms`, `gpu_wait_ms`, `xefg_sleep_ms`, `flow_owner`, `flow_deadline_ms`, `frame_pacing_effective` |
| **Dedicated/shared GPU memory & RAM pressure** | 300-frame steady-gameplay window (no loading/menus) | Separate `adapter_vram_used_mb`/`adapter_vram_budget_mb` (DXGI LOCAL), `adapter_vram_dedicated_mb`, `shared_gpu_mem_mb` (NON_LOCAL), `title_pool_used_mb`, `ram_free_min_mb`, `commit_free_min_mb`, `empty_heaps_queued` vs `scratch_arenas_released` |

## 3. Repeatable v0.1.14 vs v0.1.15 Benchmark Procedure (FG Off)
1. **Identical config:** Same console profile (e.g., `series-s`), resolution (`1920x1080`), graphics preset (`RTX 6GB`), `frame_generation=off`, `EXJIN_MODE=observe`, `EXJIN_TELEMETRY=1`, `EXJIN_TELEMETRY_WINDOW=300`, `EXJIN_GPU_TIMESTAMPS=1`, and identical `EXJIN_WEATHER` / `EXJIN_TIME` / `EXJIN_TIME_FREEZE=1`.
2. **Warm cache:** Complete shader preparation first; do **not** delete compatible `v0.7.2` shader/pipeline caches between runs.
3. **Matched route:** Wait for loading/startup warmup to settle (`window_kind=disjoint`, `phase=steady_gameplay`), then capture 3 consecutive 300-frame windows on the exact same driving/camera route.
4. **Compare apples-to-apples:** Export `exjin.diagnostics.v2` JSON from Control Center after closing the game. Reject any comparison where FG state, resolution, console profile, `phase`, or `build_fingerprint` mismatches.
5. **Reclamation check:** When testing `EXJIN_MODE=experimental`, track `empty_heaps_queued` (async release queue offers) separately from `scratch_arenas_released` (immediate drops) and verify actual `adapter_vram_used_mb` / `ram_free_min_mb` change over subsequent windows.
