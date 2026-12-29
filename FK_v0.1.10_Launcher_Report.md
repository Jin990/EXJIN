# EXJIN v0.1.10 — FK Intelligent Launcher & Runtime Control Center Report

- **Agent:** `Antigravity_FK` (`FK`), Lead UI, Frontend & Visual Experience Engineer
- **Repository:** `ss-kit/EXJIN-Test` (production `Jin990/EXJIN` untouched)
- **Branch:** `exjin-v0.1.10-fk-launcher`
- **Starting commit:** `568976e9fdf0e07ccd9439acadb5379b964b5195`
- **MK integration reference (read-only):** `origin/exjin-v0.1.10-mk-runtime` (`c3ea96b80cce150bb6555af6ff31fbedbf6cb472`)
- **AI Disclosure:** Implementation: Unknown model via Antigravity

---

## 1. Native Rust Backend Modules (`launcher/src-tauri/src/`)

Added 1,644 total / 1,522 non-blank lines of original GPL-3.0-or-later Rust backend code wired through 7 new Tauri IPC commands without adding plugin permissions to `capabilities/main.json` or touching MK's `crates/larp-gpu/`:

| File | Total / Non-blank LoC | Key Capabilities |
|---|---:|---|
| `exjin.rs` | 149 / 136 | Registers 7 Tauri commands (`exjin_system_snapshot`, `exjin_scan_caches`, `exjin_clean_caches`, `exjin_import_local_mod`, `exjin_read_session_telemetry`, `exjin_export_diagnostics_bundle`, `exjin_update_policy`). |
| `exjin/advisor.rs` | 325 / 306 | Real GPU/VRAM, CPU P/E hybrid topology (`GetLogicalProcessorInformationEx` on Windows / `sysfs` `cpu_core`/`cpu_atom` on Linux), RAM + commit pressure (`GlobalMemoryStatusEx` / `/proc/meminfo`), storage free space (`GetDiskFreeSpaceExW` / `rustix::fs::statvfs`), honest tier hints (`low-end`, `mid-range-6gb`, `mid-range`, `high-end`), `None` for unmeasured shared/driver budget. |
| `exjin/telemetry.rs` | 293 / 273 | Parses MK's exact `EXJIN_TELEMETRY=1` `fmt_log_line()` output from `c3ea96b` (`frames=`, `real_fps=`, `p50_ms`, `p95_ms`, `p99_ms`, `max_ms`, `jitter_ms`, `stalls_50/100/250`, wait shares, `vram_peak_mb`, `vram_budget_min_mb`, `ram_free_min_mb`, `pressure_max`, `raises`, `recoveries`), classifies bottlenecks matching MK's `Bottleneck` enum, leaves `generated_fps` / `fg_memory_overhead_mb` / `shared_gpu_mem_mb` as `None` when not emitted, and redacts paths/emails/tokens on export. |
| `exjin/cache.rs` | 390 / 365 | Scans shader, pipeline, streaming, and temporary buckets while skipping symlinks/reparse points, marks `.old`/`.bak`/`obsolete` entries, preserves compatible caches by default, requires `confirmed: true` and blocks cleanup during active runs. |
| `exjin/mod_import.rs` | 262 / 235 | Validates safe filenames (blocks traversal, control chars, trailing dots/spaces, reserved Windows device names), rejects symlinks/reparse points on source & destination, enforces `.dll`/`.asi`/`.luau`/`.zip` + 128 MiB cap, verifies optional SHA-256, requires explicit consent for executable mods and overwrite confirmation, copies atomically, and never executes imported code. |
| `exjin/update_policy.rs` | 225 / 207 | Native Rust enforcement of `Jin990/EXJIN` pinning, CDN allowlist, `MAX_REDIRECT_HOPS = 3`, explicit beta opt-in (`UpdateChannel::Beta && allow_beta_opt_in`), strict duplicate-rejecting `SHA256SUMS.txt` parser, GitHub attestation URL validation, and rollback consent rules. Wired into `launcher/src-tauri/src/updater/github.rs` alongside existing literal checks. |

---

## 2. Live EXJIN Control Center Drawer (`launcher/src/control-center.ts`)

- Mounted as an accessible glass slide-over drawer (`#control-center-drawer`, triggered from `#control-center-trigger` in the titlebar, `Escape`/backdrop close) preserving all existing navigation tabs (`primary`, `pages`, `subTabs`), all 8 approved themes, Reduced Transparency, RTL, and the read-only Control Center Graphics Profile chips.
- **6 live tabs wired to real Rust IPC + original TS modules:**
  1. **Advisor** — `exjin_system_snapshot` + `buildAdvisorRecommendation` + explicit user-confirmed `Apply recommendation`.
  2. **Telemetry** — `exjin_read_session_telemetry` (shows `Unavailable` for unmeasured metrics, separates native vs generated FPS) + privacy-redacted **Export diagnostics** (`exjin_export_diagnostics_bundle`).
  3. **Validator** — live `validateConfiguration()` showing conflicts, unsupported/experimental/no-reader keys, and `saved` / `timing` readback.
  4. **Caches** — `exjin_scan_caches` + selective `exjin_clean_caches` (explicit confirmation, compatible caches protected by default, locked during active runs).
  5. **Mods** — file picker + optional SHA-256 + consent/overwrite checkboxes + `exjin_import_local_mod` + honest read-only PortWatch status (awaiting verified API spec).
  6. **Updates** — displays live Rust `exjin_update_policy` snapshot + informational Beta opt-in disclosure.
- Localized `"EXJIN Control Center"` across all 14 catalogs under `launcher/src/locales/`.

---

## 3. Separated Honest Originality Measurement

Measured from source files (generated build outputs, `node_modules`, `target`, and `.git` excluded):

| Category | Total LoC | Non-blank LoC |
|---|---:|---:|
| **Original FK TS/CSS/SVG production code** (`src/exjin/*.ts`, `control-center.ts`, `dashboard.ts`, `exjin.css`, `exjin-logo.svg`) | 4,743 | **4,348** |
| **Original FK Rust production code** (`src-tauri/src/exjin.rs`, `src-tauri/src/exjin/*.rs`) | 1,644 | **1,522** |
| **Total Original FK production code** | **6,387** | **5,870** |
| Original FK test suites (separate: `exjin-v0110`, `exjin-visual`, `dashboard-integration`) | 536 | 490 |
| Launcher production TS/CSS (excl. locales) | 30,255 | 28,067 (**15.49%** original FK TS) |
| Launcher translations (14 catalogs, separate) | 34,299 | 34,299 |
| Launcher production Rust | 47,621 | 44,953 (**3.39%** original FK Rust) |
| Launcher combined production (TS/CSS + Rust, excl. locales) | 77,876 | 73,020 (**8.04%** original FK prod) |
| Full repository code (`ts`/`tsx`/`js`/`mjs`/`css`/`rs`/`py`) | 700,869 | 662,619 (**0.89%** original FK prod) |

Tests, translations, and licensed adaptations are intentionally reported separately and not counted into the production originality numerator.

---

## 4. Verification Results & Honest Sandbox Limitations

- **Frontend TypeScript + Vite build (`npm run build`):** **PASS** (`tsc --noEmit && vite build`).
- **Frontend & Contract Tests (`npm test`):** **551/551 PASS** (`0` fail, `0` cancelled, `0` skipped).
  - Verifies all 6 TS modules, read-only dashboard preset chips, shader drawer progress elements, viewport-root `#update-progress` dialog, `Support EXJIN` link allowlist, all 7 Tauri IPC command registrations, defense-in-depth `github.rs` ↔ `exjin::update_policy` wiring, and MK `fmt_log_line()` field alignment.
- **Rust compilation / `cargo test`:** **Not executed in this Linux sandbox** (`webkit2gtk-4.1` system libraries and cached `serde`/`sha2`/`regex` crates are not preinstalled, and dev tool installation is disabled by policy). Must be compiled and run with `cargo test` on the Windows CI/build machine during integration.
- **Restricted files untouched:** Zero edits to `crates/larp-gpu/`, `shaders/`, `.github/workflows/`, `package.json`, `tauri.conf.json`, `Cargo.toml`, or `capabilities/main.json`.
- **CI safety:** Zero GitHub Actions triggered on push.

---

## 5. Remaining Risks & MK Integration Requirements

1. **DXGI live memory fields:** `exjin_system_snapshot` reports `shared_gpu_memory_bytes: None` and `driver_reported_budget_bytes: None` until MK exposes `QueryVideoMemoryInfo` / `generated_fps` / `fg_overhead_mb` / `shared_gpu_mb` inside the `EXJIN_TELEMETRY=1` summary line (already parsed automatically by `exjin/telemetry.rs` when added).
2. **Beta update execution:** `exjin::update_policy` supports opt-in beta channel checks in Rust; `updater/github.rs` stays pinned to Stable until `Jin990/EXJIN` publishes marked prereleases and CI workflow approval is granted.
3. **PortWatch API:** No verified public API specification is bundled; UI keeps PortWatch explicitly read-only.
4. **Windows compile + hardware verification:** Run `cargo test` and end-to-end Windows launch tests (Control Center drawer, live `EXJIN_TELEMETRY=1` logs, cache scan/clean, local mod import, update/rollback modals) before merging to integration or publishing.
5. **Screenshots:** No headless browser/WebView binary was run on the updated Tauri backend in this turn; prior v0.1.8 rendered UI screenshots remain attached in the project artifacts (`EXJIN_v0.1.8_FK_Screenshots.zip`).
