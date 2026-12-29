# EXJIN v0.1.10 — FK Launcher, Original Engineering & Security Handover Report

- **Agent:** `Antigravity_FK` (`FK`), Lead UI, Frontend & Visual Experience Engineer
- **Repository:** `ss-kit/EXJIN-Test` (production `Jin990/EXJIN` untouched)
- **Branch:** `exjin-v0.1.10-fk-launcher`
- **Base commit:** `27480f1879437121edcfd3a53090baa34cb3c44e` (`origin/exjin-v0.1.9-integration`)
- **AI Disclosure:** Implementation: Unknown model via Antigravity

---

## 1. New Original EXJIN Subsystems (`launcher/src/exjin/`)

All 6 modules carry `SPDX-License-Identifier: GPL-3.0-or-later` and original EXJIN attribution, with barrel export `launcher/src/exjin/index.ts`.

| Module | Lines (total / non-blank) | Purpose & Safeguards |
|---|---:|---|
| `hardware-advisor.ts` | 265 / 247 | Detects GPU vendor/architecture capabilities, classifies VRAM tiers (`4 GB`–`16 GB+`), never counts shared RAM as dedicated VRAM, distinguishes `owner-control-baseline` (6 GB) from `untested-starting-point`, never modifies `frame_generation` silently, and requires explicit confirmation before applying. |
| `settings-validator.ts` | 315 / 289 | Detects conflicting, unsupported, experimental, and no-confirmed-reader keys (`texture_quality`, `desired_fps`, `graphics_quality_preset`, `sharpen_intensity`), flags `draw_scale` vs explicit LOD locks and `manual_mip_bias` vs `texture_sharpness`, and returns `ConfigReadbackEntry[]` with `live` / `frame-reset` / `next-launch` timing. |
| `diagnostics-bench.ts` | 210 / 195 | Lawful/authorized benchmark report engine (`authorized: false` rejected), strictly separates `nativeAvgFps` from `generatedAvgFps`, computes p50/p95/p99/max/1%/0.1% lows and >33/>50/>100 ms stalls, flags confounders during version comparisons, and redacts Windows/POSIX user paths, emails, and GitHub/Bearer secrets. |
| `update-guard.ts` | 428 / 402 | Enforces `Jin990/EXJIN` over HTTPS, allowed GitHub CDN redirects (`maxRedirectHops: 3`), GNU `SHA256SUMS.txt` verification (rejects mismatches/duplicates), optional Beta channel opt-in (`stable` default), official attestation URL validation, explicit rollback consent, and interrupted-download / failed-install session recovery preserving `settings.ini`, profiles, saves, and compatible caches. |
| `mod-safety.ts` | 251 / 232 | Safe local mod import validation (blocks path traversal, reserved Windows device names, control chars, symlinks/reparse points, unsupported extensions, >128 MiB files, untrusted downloads, missing consent), conflict/shadow/VISE-dependency health checks, never-auto-execute guarantee, and read-only `PortWatchIntegrationStatus` adapter (refuses to call unverified external APIs). |
| `cache-manager.ts` | 198 / 184 | Classifies shader, pipeline, streaming, and temporary caches (`protected` / `rebuildable` / `temporary`), totals disk usage, blocks cleanup while game/shader prep/update runs, requires explicit confirmation, and skips compatible caches unless explicitly unlocked. |
| `index.ts` | 9 / 8 | Barrel export for all 6 modules. |

---

## 2. UI, Accessibility & Link Fixes

- **Update & rollback dialogs unclipped (`launcher/src/shell.css`, `launcher/src/shell.ts`, `launcher/src/updates.ts`):**
  - Moved `#update-progress` out of `.exjin-workspace` to viewport root next to `#drawer-backdrop` so container stacking contexts never clip fixed centering.
  - Replaced `top: 40%; inset-inline: 10%` with centered responsive modal styling (`width: min(460px, calc(100vw - 32px)); max-height: calc(100vh - 32px); overflow-y: auto; z-index: 60`).
  - Added `role="dialog" aria-modal="true" aria-live="polite"` on `#update-progress` and `role="progressbar"` + `aria-valuenow` on the progress track.
  - Constrained `.version-picker` height with scroll overflow and flex layout.
- **Shader preparation layout & progress (`launcher/src/pages/play.ts`, `launcher/src/exjin.css`):**
  - Added inline `#shader-drawer-pct`, `#shader-drawer-eta`, `#shader-drawer-track`, and `#shader-drawer-fill` inside `#shader-drawer`, synced alongside the existing actionbar progress bar.
  - Improved wrapping (`white-space: normal; overflow-wrap: anywhere`), glass card framing, and responsive 2-column counter layout below `720px`.
- **Control Center Graphics Profile read-only (`launcher/src/pages/dashboard.ts`, `launcher/src/exjin.css`):**
  - Converted `.dash-preset-grid` from clickable `<button data-action="graphics-preset">` elements to read-only `<span class="dash-preset-pill is-readonly">` chips inside `role="list"` / `role="listitem"`.
  - Verified `Customize graphics →`, `Memory settings →`, `Runtime Readiness`, `Updates & Build`, `Open logs`/`Prepare shaders`, `Quick access`, and `Theme` remain interactive.
- **Optional Support EXJIN button (`launcher/src/shell.ts`, `launcher/src/exjin.css`, `launcher/src-tauri/src/main.rs`, all 14 `launcher/src/locales/*.ts`):**
  - Added compact full-width `Support EXJIN` button in sidebar footer using `data-action="open-link" data-link="support"`.
  - Added `("support", "https://buymeacoffee.com/jin990")` to the static `COMMUNITY_LINKS` allowlist in `launcher/src-tauri/src/main.rs`.
  - Translated `"Support EXJIN"` in all 14 locale catalogs (`ar`, `de`, `es`, `fr`, `it`, `ja`, `ko`, `pl`, `pt-BR`, `ru`, `tr`, `vi`, `zh-CN`, `zh-TW`). No ads, popups, or gated features.
- **Mods null-safety fix (`launcher/src/pages/mods.ts`):**
  - Added optional chaining guard `state.mods?.updates?.[path]` in `mods-link` handler.

---

## 3. Security Audit & Release Provenance Proposal

- [`docs/security/AXION_AUDIT_v0.1.10.md`](docs/security/AXION_AUDIT_v0.1.10.md) — Audits 8 real launcher security capability surfaces directly from source (notes explicitly that no raw AXION output file is committed in this repo). Separates actual hardening gaps (unpinned mutable GitHub Action tags, legacy `git.gtahub.st` constants in `updater.rs`/`benchmark.rs`, missing CI attestations) from legitimate safeguarded capabilities.
- [`docs/security/RELEASE_PROVENANCE_PROPOSAL.md`](docs/security/RELEASE_PROVENANCE_PROPOSAL.md) — Proposal for full SHA-pinning, `actions/attest-build-provenance`, Rust + frontend SBOMs, and `SHA256SUMS.txt` contract. **Proposal only** — zero edits to `.github/workflows/` were made.

---

## 4. Honest Originality Measurement

Measured directly from repository source files (total / non-blank LoC; generated build output, `node_modules`, `target`, and `.git` excluded):

| Scope | Total LoC | Non-blank LoC | Share |
|---|---:|---:|---:|
| New v0.1.10 `launcher/src/exjin/*.ts` | 1,676 | 1,557 | — |
| New v0.1.10 incl. `launcher/tests/exjin-v0110.test.mjs` | 1,991 | 1,840 | — |
| EXJIN original UI + modules + tests (`exjin/`, `dashboard.ts`, `exjin.css`, `exjin-logo.svg`, 3 EXJIN test suites) | 4,414 | 4,013 | — |
| Launcher `src/` (excl. `locales/`) | 29,440 | 27,286 | **14.71%** |
| Launcher `src/` (incl. `locales/`) | 63,725 | 61,571 | **6.52%** |
| Launcher `src/` + `src-tauri/src/` (excl. `locales/`) | 75,397 | 70,697 | **5.68%** |
| Full repository code (`ts`/`tsx`/`js`/`mjs`/`css`/`rs`/`py`) | 698,317 | 660,229 | **0.61%** |

**Honest assessment:** The 20% overall-project originality target is **not yet reached** (0.61% of full repo, 14.71% of launcher `src/` excluding locales). We intentionally did not inflate line counts or disguise upstream VODKA code. Reaching 20% of the launcher requires wiring native Tauri commands/UI panes for these 6 subsystems plus coordinated Rust-side EXJIN features with MK.

---

## 5. MK Runtime Telemetry Interface Contract Proposal

No files in `crates/larp-gpu/` were edited. Proposed JSON/IPC snapshot schema for MK to expose so `settings-validator.ts`, `diagnostics-bench.ts`, and F9/F10 can replace static readback notes with measured runtime values:

```ts
export interface ExjinRuntimeTelemetryV1 {
  schema: 'exjin.telemetry.v1'
  nativeFps: number | null
  generatedFps: number | null
  nativeFrameTimeMs: number | null
  onePercentLowFps: number | null
  dedicatedVramUsedMb: number | null
  dedicatedVramBudgetMb: number | null
  sharedGpuMemUsedMb: number | null
  effectiveConsoleProfile: 'series-s' | 'series-x' | 'ps5-pro' | null
  effectiveSettings: Record<string, string>
  applyStates: Record<string, 'applied' | 'pending-reset' | 'restart-required' | 'unsupported' | 'failed'>
  activeLimiter: string | null
  shaderPrepActive: boolean
}
```

---

## 6. Verification Results

- **Build (`cd launcher && npm run build`):** PASS (`tsc --noEmit && vite build`, 101 modules, `1.44s`, `0` errors).
- **Unit & Regression Tests (`cd launcher && npm test`):** **550/550 PASS** (`0` fail, `0` cancelled, `0` skipped, `12.95s`).
  - Includes new [`launcher/tests/exjin-v0110.test.mjs`](launcher/tests/exjin-v0110.test.mjs) covering all 6 original modules, read-only dashboard preset chips, inline shader drawer elements, viewport-root `#update-progress` dialog, and allowlisted `COMMUNITY_LINKS` support URL.
- **Boundary check:** Zero edits to `crates/larp-gpu/`, `shaders/`, `.github/workflows/`, `package.json`, `tauri.conf.json`, or `Cargo.toml`. Version strings remain `0.1.9` pending coordinated release bump.
- **CI safety:** `.github/workflows/` contains zero `push`/`create` triggers.

---

## 7. Outstanding Limitations & Integration Instructions

1. **Pure TypeScript subsystem modules:** All 6 new modules under `launcher/src/exjin/` are tested and exported, ready to be wired into dedicated Tauri IPC commands and UI views in the next integration slice without disrupting v0.1.9 behavior.
2. **Rust compilation / Windows runtime tests:** `cargo test` for Tauri Windows targets, live GPU telemetry, shader cache reuse, and in-game F9/F10 overlays require Windows hardware verification (not available in this Linux sandbox).
3. **AXION report & PortWatch API:** Neither the raw AXION report nor a verified PortWatch API specification is present in `ss-kit/EXJIN-Test`; both are documented honestly without guessing.
4. **Integration order:** Merge/cherry-pick `exjin-v0.1.10-fk-launcher` onto the v0.1.10 integration branch after MK review. Do not touch `Jin990/EXJIN` `main` or publish until Windows smoke tests and coordinated version bump are complete.
