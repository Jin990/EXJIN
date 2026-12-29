# EXJIN v0.1.9 — Preset & Settings Engineering Report (`Antigravity_FK`)

- **Agent Identity:** `Antigravity_FK` (Lead UI, Frontend & Visual Experience Engineer)
- **Repository:** `ss-kit/EXJIN-Test`
- **Base Branch / Verified Base Commit:** `exjin-v0.1.8-integration` / `ea0737b2bbe62bc071a26c2dca23f248f589679b`
- **Development Branch:** `exjin-v0.1.9-fk-settings` *(independent branch; no PR, no merge to `main`, no release, no GitHub Actions triggered)*
- **Scope:** Ordinary graphics preset regression fix, safe reversible v0.1.8 → v0.1.9 legacy override migration, complete settings audit matrix, effective settings & conflict visibility, dashboard VRAM verdict bug fix, VRAM fit clarity, 14-locale translations, and regression tests.
- **Preserved:** All 8 approved premium themes, current EXJIN branding and macOS-inspired sidebar layout, updater security / official repo pinning (`Jin990/EXJIN`), shader files, GPU runtime scheduling, transactional saving/rollback, and user data/caches.

---

## 1. Root-Cause Analysis

1. **Aggressive untested overrides injected by EXJIN v0.1.8 ordinary presets:**
   - Comparing `ea0737b` against upstream VODKA v0.9.2 (`2e45369`) shows that v0.1.7/v0.1.8 added `QUALITY_OVERRIDE_KEYS` (37 keys), `RESET_TEX_LOD_SCALES` (7 keys), and 18 explicit overrides (`buildTierEngineOverrides()`) into every ordinary graphics preset — writing **57+ `Page::Untested` engine keys** into `settings.ini` per click.
   - `Max FPS`, `Performance`, and `RTX 6GB` forced `vrs_enabled = on`.
   - All 6 presets forced `async_compute_enabled = on`.
   - All 6 presets forced `lod_scale` and `grass_lod`. In `crates/larp-hle/src/settings.rs:1283-1315`, `apply_draw_scale()` explicitly skips any key where `o.written().is_some()`, so pinning `lod_scale` and `grass_lod` silently **disabled `draw_scale`** from controlling object and grass distances.
   - All 6 presets forced `texture_quality`, whose registry entry in `crates/larp-game/src/settings.rs:1668` explicitly states *"no reader of it was found."*
   - All 6 presets called `smartFrameGeneration()`, silently re-enabling `frame_generation = 2x` (and modifying `useMfgUnlocker`) even after a user chose `FG Off`.
   - `Quality` and `Ultra Quality` shared identical verified controls (`quality`, `full`, `100%`, `100%`) and differed only in untested overrides.
2. **Additional defects caught during audit & testing:**
   - **Dashboard VRAM badge bug (`launcher/src/pages/dashboard.ts:31`):** `vramStatusLabel()` matched `case 'ok':` instead of `case 'fits':` (the real `ConfigFit['verdict']` type), causing healthy fits to display `"Pending"` instead of `"Fits"`.
   - **PS5 Pro recognition bug under clean presets (`launcher/src/graphics-presets.ts:296`):** `activeProDetail()` returned `undefined` whenever `graphicsPresets().some(matchesPreset)` was `true`. Once ordinary presets stopped writing `bvh_quality`, selecting `PS5 Pro` on top of `Quality` misreported the console profile as `Series X`. Removed the obsolete guard so `PS5 Pro` composes cleanly with any v0.1.9 preset.
   - **Separate unmounted legacy module flagged:** `launcher/src/optimizer.ts` (`sixGbSettings`) is not rendered in the active UI (only referenced by `shell.ts:901` and `optimizer-preview.test.mjs`) and still contains `vrs_enabled: 'on'`, `texture_quality: 'low'`, and `frame_generation: '2x'`. Left untouched here to keep scope minimal; flagged for MK/ChatGPT coordination.
3. **Series X vs Series S mismatch investigation:**
   - No silent runtime bug was reproduced in `apps/larp` (`--console` passes through `launcher/src-tauri/src/process/environment.rs:586` → `apps/larp/src/main.rs:445` → `larp_gpu::console::set`).
   - Documented sources where `Series S` can appear despite intending `Series X`:
     1. Default config in `launcher/src-tauri/src/config.rs:192` is `"series-s"`.
     2. Invalid `launch.console` strings (e.g., `"ps5-pro"` or `"Series X"` written manually) are silently repaired to `"series-s"` in `config.rs:492-498`.
     3. `Trim to fit` (`launcher/src/vram-fit.ts:132`) and `PC Setup` recommended preset (`pcsetup.rs:540`) lower `< 8 GB` cards to `series-s`.
     4. Changing `Console profile` while the game is already running updates only the saved config JSON — the active run stays on its launch `--console` value until restart. Added an explicit in-UI note (`"Saved config. Console changes apply on next launch."`) in `launcher/src/pages/settings/presets.ts`.

---

## 2. Before / After Graphics Preset Matrix

Ordinary v0.1.9 presets write **only 8 verified `Page::Picture` keys** (`upscaler`, `upscaler_mode`, `texture_detail`, `texture_sharpness`, `anisotropic_filtering`, `draw_scale`, `crowd_density`, `traffic_density`) and `launch: {}`. They **never** write `vrs_enabled`, `async_compute_enabled`, `lod_scale`, `grass_lod`, `texture_quality`, `manual_mip_bias`, `frame_generation`, `frame_generator`, `useMfgUnlocker`, `console`, `resolution`, or any `Page::Untested` override.

| Preset | Before (v0.1.8) | After (v0.1.9 — verified keys only) |
|---|---|---|
| **Max FPS** | `performance`, `draw 50%`, `density 40%`, `2 levels down`, `aniso off`, `lod 0.5`, `grass 0.5`, `vrs on`, `async on`, `FG 2x`, + 50 untested keys | `upscaler_mode: performance`, `draw_scale: 50%`, `crowd/traffic: 40%`, `texture_detail: 2 levels down`, `texture_sharpness: sharp`, `anisotropic_filtering: off` |
| **Performance** | `balanced`, `draw 70%`, `density 50%`, `1 level down`, `aniso on`, `lod 0.75`, `grass 0.75`, `vrs on`, `async on`, `FG 2x`, + 50 untested keys | `upscaler_mode: balanced`, `draw_scale: 70%`, `crowd/traffic: 50%`, `texture_detail: 1 level down`, `texture_sharpness: sharp`, `anisotropic_filtering: on` |
| **RTX 6GB** *(optional, reuses profile in place)* | `balanced`, `draw 60%`, `density 25%`, `1 level down`, `aniso on`, `lod 1`, `grass 0.75`, `vrs on`, `async on`, `FG 2x`, + 50 untested keys | `upscaler_mode: performance` (DLSS Perf on NVIDIA / FSR Perf fallback), `draw_scale: 60%`, `crowd/traffic: 25%`, `texture_detail: 1 level down`, `texture_sharpness: sharp`, `anisotropic_filtering: on` *(manual mip bias left unset/0, console & FG untouched)* |
| **Balanced** | `quality`, `draw 100%`, `density 75%`, `full`, `aniso on`, `lod 1`, `grass 1`, `vrs off`, `async on`, `FG 2x`, + 50 untested keys | `upscaler_mode: quality`, `draw_scale: 100%`, `crowd/traffic: 75%`, `texture_detail: full`, `texture_sharpness: sharp`, `anisotropic_filtering: on` |
| **Quality** | `quality`, `draw 100%`, `density 100%`, `full`, `aniso on`, `lod 1`, `grass 1`, `vrs off`, `async on`, `FG 2x`, + 50 untested keys | `upscaler_mode: quality`, `draw_scale: 100%`, `crowd/traffic: 100%`, `texture_detail: full`, `texture_sharpness: sharp`, `anisotropic_filtering: on` |
| **Ultra Quality** | `quality`, `draw 100%`, `density 100%`, `full`, `aniso on`, `lod 1.5`, `grass 1.5`, `vrs off`, `async on`, `FG 2x`, + 50 untested keys | `upscaler_mode: ultra quality`, `draw_scale: 100%`, `crowd/traffic: 125%`, `texture_detail: full`, `texture_sharpness: sharp`, `anisotropic_filtering: on` |
| **Custom** | Restored keys incl. `useMfgUnlocker` | Restores verified keys only (strips legacy untested keys from old v0.1.8 snapshots; accepts empty `launch: {}`) |

### Starting Recommendations by VRAM (`recommendedVramTier()` — never auto-applied, not guarantees)
| VRAM | Preset Starting Point | Console Hint | Texture Detail | Notes |
|---|---|---|---|---|
| **4 GB** | `Max FPS` | `Series S` | `2 levels down` | Unverified starting point; consider FG Off |
| **6 GB** | `RTX 6GB` | `Series S` | `1 level down` | Starting point from RTX 3050 6 GB owner control; monitor VRAM before FG |
| **8 GB** | `Balanced` | `Series S` | `full` | Series X may be tight at higher resolutions or with FG |
| **12 GB** | `Quality` | `Series X` | `full` | Monitor headroom with Ray Reconstruction or FG |
| **16 GB+** | `Ultra Quality` | `Series X` | `full` | Higher presets and PS5 Pro remain optional / untested on unverified cards |

---

## 3. Legacy v0.1.8 → v0.1.9 Configuration Migration Design

- **Detection (`detectLegacyPresetOverrides()` in `launcher/src/graphics-presets.ts`):**
  - Strictly **read-only** — zero automatic mutation at startup.
  - Compares saved non-default values against the exact v0.1.8 signature for each of the 6 tiers (`LEGACY_V018_PRESET_KEYS`: 37 quality overrides + 20 extra keys incl. `vrs_enabled`, `async_compute_enabled`, `lod_scale`, `grass_lod`, `manual_mip_bias`).
  - Excludes keys owned by an active `ps5-pro` console profile (`activeProDetail()`).
  - Requires **≥70% exact key match** against a v0.1.8 tier before classifying keys as legacy-preset-owned (`exactKeys`).
  - Any key whose saved value diverges from the matched v0.1.8 tier is placed in `manualKeys` and **preserved untouched**.
  - Unmatched manual overrides never populate `exactKeys`; instead, `detectSettingConflicts()` surfaces honest conflict warnings when `lod_scale` / `grass_lod` / `small_cull_threshold` pin `draw_scale`, or when `manual_mip_bias != 0` overrides `texture_sharpness`.
- **Execution (`resetLegacyPresetOverrides()`):**
  - Triggered only via the explicit **`Reset legacy overrides`** button in `#legacy-override-banner` on Graphics settings (hidden when clean).
  - Routes through `applyWithUndo({ launch: {}, settings }, ...)` — transactional save, config/INI failure rollback, **100% reversible via Undo**.
  - Never touches `manualKeys`, `console`, `resolution`, `frame_generation`, `frame_rate`, `hdr`, themes, paths, or profile snapshots.
- **Custom Snapshot Safety (`customPreset()`):**
  - Loading an older v0.1.8 Custom mix from `localStorage` filters out every legacy untested key and restores only the 8 verified preset keys.

---

## 4. Settings Audit Matrix (Key Controls & Registry Classification)

Source of truth: `crates/larp-game/src/settings.rs` (177 total entries: 82 `untested(...)`, 114 `Page::Controller`, remainder `Page::Picture`), `crates/larp-hle/src/settings.rs`.

| Setting / Key | Accepted Values | Frontend / Saved Location | Runtime Consumer / Write Path | HW / Provider Notes | Default | Timing | Status |
|---|---|---|---|---|---|---|---|
| `resolution` | 24 sizes (`1280×720`–`5120×2160`) | Display (`launch.resolution` → `LARP_RESOLUTION`) | `Target::OutputSize` (`0x654`/`0x658`), `larp-ultrawide` for unlisted sizes | All GPUs | Auto (per console & display) | Start-only | Verified |
| `display_mode` | `borderless`, `windowed` | Display (`settings.ini`) | `larp_gpu::ask_display_mode` | All GPUs | `borderless` | Live | Verified |
| `hdr` / `hdr_*` | `off`/`on`; nits/0–100 | Display (`settings.ini`) | `larp_gpu::hdr::*`, `0x484`/`0x488`/`0x474` | Needs OS HDR10 | `off` / `1000`/`50`/`50`/`150` | `hdr` Start; sliders Live | Verified |
| `frame_rate` | `20, 30, 40, 60, 120` | Display (`settings.ini`, `LARP_FRAME_RATE`) | `0x660` (`Kind::U32`), `larp_gpu::frame::configure_fps` | All GPUs | Title default | Live | Verified |
| `frame_pacing` | `off`, `on` | Display (`settings.ini`, `LARP_FRAME_PACING`) | `larp_gpu::frame::set_frame_pacing` | All GPUs | `on` | Live | Verified |
| `sync_interval` | `1, 2, 3, 4` | Display (`settings.ini`) | `0x664` (`Kind::U32`) — only used when cap is 0 | All GPUs | Title default | Reset | Verified |
| `upscaler` | `off`, `dlss`, `fsr`, `xess` | Graphics (`settings.ini`, `LARP_UPSCALER`) | `larp_gpu::dlss::ask_upscaler` | DLSS: NVIDIA; FSR: all; XeSS: runtime pkg | DLSS on NVIDIA, else FSR | Reset | Verified |
| `upscaler_mode` | `native`, `ultra quality`, `quality`, `balanced`, `performance`, `ultra performance` | Graphics (`settings.ini`, `LARP_UPSCALER_SCALE`) | `larp_gpu::dlss::ask_scale` | `native` gated by `allowsNative()` | Series S: `quality`; Series X: `performance` | Reset | Verified |
| `upscaler_sharpening` | `off`, `0.1`–`1` | Graphics (`settings.ini`, `LARP_SHARPENING`) | `larp_gpu::sharpen::ask` | DLSS/FSR | `0.2` | Live | Verified |
| `upscaler_sharpener` | `rcas`, `cas`, `nis` | Graphics (`settings.ini`, `LARP_SHARPENER`) | `larp_gpu::sharpen::ask_mode` | CAS: DLSS only | `rcas` | Live | Verified |
| `ray_reconstruction` | `off`, `on` | Graphics (`settings.ini`, `LARP_RR`) | `larp_gpu::rr::ask` | NVIDIA + `nvngx_dlssd.dll` | `off` | Live (spatial filters at start) | Verified |
| `raw_reflections` | `off`, `on` | Graphics (`settings.ini`, `LARP_RR_RAW`) | `larp_gpu::rrraw::ask` | NVIDIA + DLSS + RR at start | `off` | Start-only | Verified |
| `frame_generation` | `off`, `2x`, `3x`, `4x` | Graphics (`settings.ini`, `LARP_FRAME_GENERATION`) | `larp_gpu::dlssfg::ask` | FSR: `2x`; XeSS: `2x` NV/AMD, up to `4x` Arc; DLSS: RTX 40/50 or unlocker | `off` | Live (XeSS: Start) | Verified |
| `frame_generator` | `dlss`, `fsr`, `xess` | Graphics (`settings.ini`, `LARP_FRAME_GENERATOR`) | `larp_gpu::dlssfg::ask_generator` | Fallback to FSR on non-NVIDIA | DLSS on NVIDIA, else FSR | Live (XeSS: Start) | Verified |
| `reflex` | `off`, `on`, `boost` | Graphics (`settings.ini`, `LARP_REFLEX`) | `larp_gpu::reflex::set` | NVIDIA only | `on` | Live | Verified |
| `frame_warp` / `_reach` | `off`/`on`; `1.0`–`4.0` | Graphics (`settings.ini`) | `larp_gpu::framewarp::set_mode` / `set_reach` | RTX + `nvngx_latewarp.dll`, not FSR/XeSS FG | `off` / `1.9` | Live | Verified |
| `texture_detail` | `full`, `1 level down`, `2 levels down` | Graphics (`settings.ini`, `LARP_TEXTURE_DETAIL`) | `larp_gpu::cardmem::ask_texture_drop` | All GPUs | `full` | Live | Verified |
| `texture_sharpness` | `sharp`, `soft`, `off` | Graphics (`settings.ini`, `LARP_SECONDARY_MIP_BIAS`) | `larp_gpu::ask_texture_sharpness` | Overridden if `manual_mip_bias != 0` | `sharp` | Start-only | Verified |
| `anisotropic_filtering` | `off`, `on` | Graphics (`settings.ini`, `LARP_ANISO_16`) | `larp_gpu::ask_aniso16` | Rebuilds some pipelines | `on` | Start-only | Verified |
| `full_reflections` | `off`, `on` | Graphics (`settings.ini`, `LARP_FULL_REFLECTIONS`) | `FULL_REFLECTIONS` (`apps/larp`) | Costs GPU time | `off` | Start-only | Verified |
| `draw_scale` | `20%`–`150%` | Graphics (`settings.ini`, `LARP_DRAW_SCALE`) | `apply_draw_scale()` (`larp-hle/src/settings.rs:1311`) | **Overridden** if `lod_scale`/`grass_lod`/`small_cull_threshold` are set | `100%` | Live | Verified (conflicts guarded) |
| `crowd_density` | `0%`–`150%` | Graphics (`settings.ini`, `LARP_CROWD_DENSITY`) | `crate::population::set_crowd` | Build 1.0.2.1 | `100%` | Live | Verified |
| `traffic_density` | `0%`–`150%` | Graphics (`settings.ini`, `LARP_TRAFFIC_DENSITY`) | `crate::population::set_traffic` | Build 1.0.2.1 | `100%` | Live | Verified |
| `scaling_mode` | `1/1`..`29/30` | Advanced (`settings.ini`) | `0x594` (`Kind::I32`) — unused while DLSS/FSR/XeSS active | All GPUs | Title default | Reset | Verified |
| `taa` | `0, 1, 2` | Advanced (`settings.ini`) | `0x4CC` (`Kind::I32`) — protected from `0` during external upscaling | `LARP_ALLOW_TAA_OFF=1` overrides | Title default | Reset | Verified |
| `gamma` | `0`–`30` | Display (`settings.ini`) | `0x490` (`Kind::U32`), `frame_settings_listener_gamma_q` | All GPUs | Title `15` (2.4) | Live | Verified |
| `perf_overlay` / `panel_scale` / `panel_key` / `perf_alerts` | See registry | Display/Launcher (`settings.ini`) | `larp_gpu::overlay::*` | All GPUs | `off`/`100%`/`f9`/`auto` | Live | Verified |
| `lod_scale` | `0.25`–`4` | Experimental (`settings.ini`) | `0x524` (`Kind::F32`) | **Blocks `draw_scale`** when set | Title default | Live | **Conflicting / Untested** |
| `grass_lod` | `0.25`–`4` | Experimental (`settings.ini`) | `0x518` (`Kind::F32`) | **Blocks `draw_scale`** when set | Title default | Live | **Conflicting / Untested** |
| `small_cull_threshold` | `0`–`4` | Experimental (`settings.ini`) | `0x55C` (`Kind::F32`) | **Blocks `draw_scale`** when set | Title default | Live | **Conflicting / Untested** |
| `manual_mip_bias` | `-2`–`1` | Experimental (`settings.ini`) | `0x620` (`Kind::F32`) + `larp_gpu::ask_manual_mip_bias` | Non-zero **overrides `texture_sharpness`** at start | Title default (`0`) | Start+Live | **Conflicting / Untested** |
| `texture_quality` | `low`/`medium`/`high`/`ultra` | Experimental (`settings.ini`) | `0x4D4` (`Kind::I32`) | **No engine reader found** | Title default | Live | **Ineffective / Untested** |
| `desired_fps` | `30`/`40`/`60` | Experimental (`settings.ini`) | `0x49C` (`Kind::U32`) | **No engine reader found** (separate from `frame_rate`) | Title default | Live | **Ineffective / Untested** |
| `graphics_quality_preset` | `0`–`3` | Experimental (`settings.ini`) | `0x4AC` (`Kind::F32`) | **No engine reader found** | Title default | Live | **Ineffective / Untested** |
| `sharpen_intensity` | `0`–`2` | Experimental (`settings.ini`) | `0x5B4` (`Kind::F32`) | **No engine reader found** (separate from `upscaler_sharpening`) | Title default | Live | **Ineffective / Untested** |
| `texture_streaming_quality` | `low`/`medium`/`high`/`ultra` | Experimental (`settings.ini`) | `0x564` (`Kind::I32`) | Unverified host effect | Title default | Live | **Untested** |
| `ped_max_texture_quality` / `ped_prop_max_texture_quality` | `low`/`medium`/`high`/`ultra` | Experimental (`settings.ini`) | `0x57C` / `0x580` (`Kind::I32`) | Unverified host effect | Title default | Live | **Untested** |
| `vehicle_max_texture_quality` / `vehicle_hd_count` | `QUALITY` / `0`–`8` | Experimental (`settings.ini`) | `0x5D8` / `0x5DC` (`Kind::I32`) | Unverified host effect | Title default | Live | **Untested** |
| `vrs_enabled` | `off`, `on` | Experimental (`settings.ini`) | `0x619` (`Kind::Bool`) | Previously forced `on` by Max FPS / Perf / RTX 6GB | Title default | Live | **Untested (removed from presets)** |
| `async_compute_enabled` | `off`, `on` | Experimental (`settings.ini`) | `0x4F0` (`Kind::Bool`) | Previously forced `on` by all 6 tiers | Title default | Live | **Untested (removed from presets)** |
| `lighting_quality` | `low`/`medium`/`high`/`ultra` | Experimental (`settings.ini`) | `0x4B4` (`Kind::I32`) | Unverified host effect | Title default | Live | **Untested** |
| `reflection_quality` | `low`/`medium`/`high`/`ultra` | Experimental (`settings.ini`) | `0x4C4` (`Kind::I32`) — crash reported if changed live | Forced to `3.0` when `beer::armed()` | Title default | Start-only | **Untested** |
| `streamBudget` / `cardBudget` / `keptMipsMb` | MiB (`0` = auto) | Advanced (`config.launch`) | `larp-gpu::cardmem` / `budget.ts` | Measured vs estimated split in `vram-fit.ts` | `0` (Auto) | Start-only | Verified (launch config) |

---

## 5. Exact Changed Files (vs `ea0737b2bbe62bc071a26c2dca23f248f589679b`)

- `launcher/src/graphics-presets.ts` — Verified-only 6 presets, independent FG/console, removed obsolete `activeProDetail` guard, `LEGACY_V018_PRESET_KEYS`, `legacyV018Signature()`, `detectLegacyPresetOverrides()`, `resetLegacyPresetOverrides()`, `detectSettingConflicts()`, `recommendedVramTier()`, filtered `customPreset()`.
- `launcher/src/pages/dashboard.ts` — Fixed `vramStatusLabel` (`case 'fits':` instead of `case 'ok':`).
- `launcher/src/pages/settings/graphics-top.ts` — Added `#legacy-override-banner` / `#setting-conflict-banner`, removed untested `texture_quality`/`lod_scale` rows from preset preview.
- `launcher/src/pages/settings/presets.ts` — Added `"Saved config. Console changes apply on next launch."` disclosure when a game session is active.
- `launcher/src/pages/settings/settings.css` — Added `.legacy-override-banner` styles matching `.experimental-warning`.
- `launcher/src/shell.ts` — Imported and dispatched `reset-legacy-overrides`.
- `launcher/src/vram-fit.ts` — Added explicit `"Estimate only ({0} GB dedicated). Not a guaranteed limit."` copy distinguishing estimates from measured last-run peak.
- `launcher/src/locales/{ar,de,es,fr,it,ja,ko,pl,pt-BR,ru,tr,vi,zh-CN,zh-TW}.ts` — Added 15 localized strings to all 14 locale catalogs.
- `launcher/tests/graphics-presets.test.mjs` — Updated tier & RTX 6GB tests; added regression coverage for all 6 v0.1.8 legacy tier migrations, customized RTX 6GB preservation, unmatched manual override preservation, conflict detection, v0.1.8 Custom snapshot filtering, and `recommendedVramTier()`.
- `launcher/tests/budget.test.mjs` — Explicitly set `frame_generation: '2x'` in Trim fixtures that previously relied on presets auto-enabling FG.
- `launcher/tests/dashboard-integration.test.mjs` — Updated mock `verdict` to `'fits'` and asserted `>Fits<` renders.
- `FK_v0.1.9_Preset_Settings_Report.md` — This report.

---

## 6. Local Build & Test Results

- `npm run build` (`tsc --noEmit && vite build`): **PASS** (`1.50s`, 101 modules, 0 TypeScript errors)
- `npm test` (`launcher/tests/*.test.mjs`): **539 / 539 PASS** (`0 fail`, `0 cancelled`, `0 skipped`, `13.58s`)
  - Includes all new v0.1.9 regression tests, `localization.test.mjs` (all 14 locales), `theme-contrast.test.mjs`, `exjin-identity.test.mjs`, `exjin-visual.test.mjs`, `budget.test.mjs`, `graphics-presets.test.mjs`, `dashboard-integration.test.mjs`, `rollback.test.mjs`, `setting-save.test.mjs`.

---

## 7. Remaining Hardware Validation Requirements

- Correcting preset definitions alone cannot guarantee elimination of every rendering or frame-pacing issue.
- Still requires physical Windows 11 testing on the owner's **RTX 3050 6 GB** laptop (and broader NVIDIA RTX, AMD RX 6000+, and Intel Arc GPUs when available):
  1. Confirm upgrading a real v0.1.8 `settings.ini` surfaces `#legacy-override-banner`, preserves customized overrides, clears only legacy keys, and restores them cleanly via `Undo`.
  2. Confirm persisted `settings.ini` and in-game F10 readback match after restart for `Series S`, `Series X`, `PS5 Pro`, `RTX 6GB`, and `FG Off`.
  3. Confirm visual fidelity and frame-time behavior of `draw_scale` with `lod_scale` / `grass_lod` cleared back to console defaults.
  4. Coordinate with MK on F10 live apply-state badges, F9 limiter reasons, and whether to remove/update the unmounted `launcher/src/optimizer.ts` (`sixGbSettings`).

---

## 8. Branch & Commit Notes

- **Branch:** `exjin-v0.1.9-fk-settings` (branched from `ea0737b2bbe62bc071a26c2dca23f248f589679b`)
- **Final commit SHA:** Reported in the handover message alongside push verification (`ss-kit/EXJIN-Test` only; no PR, no merge to `main`, no release, no CI triggered).

---

## 9. AI Disclosure

- Implementation: Unknown model via Antigravity
