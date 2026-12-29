# EXJIN v0.1.10 — FK Final Security, Integration & Launcher Reliability Report

- **Agent:** `Antigravity_FK` (`FK`), Lead UI, Frontend & Visual Experience Engineer
- **Repository:** `ss-kit/EXJIN-Test` (production `Jin990/EXJIN` untouched)
- **Branch:** `exjin-v0.1.10-fk-launcher`
- **Starting commit:** `a02a0205617f7340157fe202d50e785462e7ef3c`
- **MK runtime reference (read-only):** `origin/exjin-v0.1.10-mk-runtime` (`c9733fa` — *EXJIN Pulse, Adaptive Reserve, Memory, Stream, Shader, and Cadence*)
- **AI Disclosure:** Implementation: Unknown model via Antigravity

---

## 1. Priority 1 — Confirmed Filesystem Security Fixes

- **Trusted backend roots (`launcher/src-tauri/src/exjin.rs`):**
  - `exjin_system_snapshot`, `exjin_scan_caches`, `exjin_clean_caches`, and `exjin_import_local_mod` resolve cache and mod destinations exclusively from `config::Config::load(&state.base)` on the backend (and `mods::validate_extra_dir(&cfg, &cfg.paths.mods_dir)` for extra mod directories). Arbitrary frontend-supplied `config` and `target_dir` root parameters were removed.
- **Full path & ancestor symlink/reparse validation (`exjin/cache.rs`, `exjin/mod_import.rs`):**
  - `validate_safe_absolute_dir()` rejects relative paths, `Component::ParentDir` (`..`), and symlinks / Windows junctions / `FILE_ATTRIBUTE_REPARSE_POINT` across **all existing ancestors**, not just the leaf directory.
  - `mod_import.rs` validates source ancestors, blocks reserved Windows device names (including `COM¹`–`COM³` and `LPT¹`–`LPT³`), trailing dots/spaces, and control chars.
- **Exclusive temporary files & atomic commit (`exjin/mod_import.rs`):**
  - Replaced predictable PID-based temp filenames with `tempfile::NamedTempFile::new_in(&canon_dst)` (CSPRNG, exclusive creation, auto-deleted on drop on every failure path).
  - Re-checks destination safety immediately prior to commit; commits via `persist_noclobber` when `overwrite_confirmed == false` or `persist` when explicitly confirmed (still refusing symlink targets).
- **Executable & scripted mod consent (`exjin/mod_import.rs`, `control-center.ts`):**
  - Enforces `user_confirmed == true` for `.dll`, `.asi`, **and** `.luau` scripts (plus `.zip` archives), reports `mod_kind`, `executable`, `scripted`, `auto_executed: false`, and explicit `activation_note` (e.g., `.luau` requires VISE + `vise-luau.asi`).

---

## 2. Priority 2 — Cache Preservation (`exjin/cache.rs`)

- **Removed filename incompatibility heuristic:** Directories/files named `.old`, `.bak`, or `obsolete` are **never** marked incompatible by name alone.
- **Metadata-only compatibility:** Reads optional `.exjin-cache-meta.json` (non-symlink, ≤64 KiB). Missing, unreadable, or unverified entries return `CompatibilityState::Unknown` and stay `Protected` by default.
- **Recognizes real EXJIN cache directories:** `shaders` / `shader-cache`, `pipelines` / `pipeline-cache`, `dstorage` / `dstorage-store` / `inflate_cache` / `data.bin` / `index.bin` / `zlib-*.dat|.idx`, `image` / `images` / `image-cache` / `imgcache`, `streaming` / `texcache`, and `temp` / `.part` / `.partial` / `.tmp` / `.lock`.
- **Active-operation lockout:** `exjin_clean_caches` enforces `begin_operation`, `!state.runner.busy()`, `!state.benchmark.active`, `!updater::busy()`, and `confirmed == true`.

---

## 3. Priority 3 — MK `c9733fa` Telemetry & Opt-In Runtime Controls

- **Exact `exjin-pulse` (`c9733fa`) compatibility (`exjin/telemetry.rs`):**
  - Parses `exjin-pulse` structured lines (`schema: "exjin.telemetry.v2"`, `formatVersion: "exjin-pulse-v2" | "exjin-telemetry-v1"`), including `summary=` stripping, `commit_free_min_mb=`, and literal `unknown` → `None` (never `0`).
  - Separates **`nativeFps`** (`real_fps`), **`generatedFps`**, and **`displayedFps`**.
  - Separates **`fgMeasuredOverheadMb`** (`Measured` badge) from **`fgReservedBudgetMb`** (`Estimated` badge).
  - Detects and flags stale sessions (`isStale: true` when log age > 1 hour).
- **User-controlled opt-in preferences (`exjin.rs`, `process/runner.rs`, `control-center.ts`):**
  - Persists `ExjinRuntimePrefs` strictly OFF by default (`telemetryEnabled: false`, `adaptivePolicy: "off"`, `telemetryWindow: 300`) in `<base>/exjin-prefs.json` via atomic write.
  - Injects `EXJIN_TELEMETRY=1`, `EXJIN_TELEMETRY_WINDOW`, and `EXJIN_ADAPTIVE_POLICY` on `Kind::Play` in `process/runner.rs` **only** when explicitly enabled by the user.

---

## 4. Priority 4 — Updater Verification, Control Center Localization & Diagnostics Export

- Verified end-to-end updater defenses: `github.rs` pins `repos/Jin990/EXJIN` literally and cross-checks `exjin::update_policy` (`MAX_REDIRECT_HOPS`, `ALLOWED_CDN_HOSTS`, `is_channel_allowed`, `parse_strict_sha256` alongside `parse_checksum`). `update-guard.ts` tests failed downloads, invalid/duplicate checksums, redirect rejection, beta opt-in, interrupted installs, explicit rollback consent, and preserved paths.
- Localized **47 new Control Center keys** (`46` scanned + `"Estimated"`) across **all 14 locale catalogs** (`ar`, `de`, `es`, `fr`, `it`, `ja`, `ko`, `pl`, `pt-BR`, `ru`, `tr`, `vi`, `zh-CN`, `zh-TW`), in addition to prior `"Support EXJIN"` and `"EXJIN Control Center"`.
- Diagnostics export button (`exjin_export_diagnostics_bundle`) disables while the game runs and states clearly that export becomes available once the game has stopped, redacting paths/emails/tokens before atomic save.

---

## 5. Priority 5 — Separated Originality Measurement & Verification

### Separated Originality (non-blank / total LoC; excludes `dist/`, `target/`, `node_modules/`, `.git/`)
| Category | Total / Non-blank LoC | Share |
|---|---:|---:|
| **Original FK TS/CSS/SVG prod** (`src/exjin/*.ts`, `control-center.ts`, `dashboard.ts`, `exjin.css`, `exjin-logo.svg`) | 4,832 / **4,434** | **15.75%** of launcher TS/CSS (excl. locales) |
| **Original FK Rust prod** (`src-tauri/src/exjin.rs`, `src-tauri/src/exjin/*.rs`) | 2,223 / **2,071** | **4.55%** of launcher Rust |
| **Total Original FK production code** | **7,055 / 6,505** | **8.83%** of launcher prod · **0.98%** of full repo |
| Original FK test suites (separate) | 583 / 532 | **4.41%** of launcher tests |
| Translations (14 catalogs, separate) | 34,957 / 34,957 | Reported separately |

### Build & Test Verification
- **`npm run build` (`tsc --noEmit && vite build`):** **PASS** (0 errors).
- **`npm test`:** **552/552 PASS** (`0` fail, `0` cancelled, `0` skipped, `13.27s`).
  - Added security regression tests confirming backend-resolved roots, ancestor link validation, `DirectStorageCache`/`ImageCache`/`PipelineCache`/`ShaderCache` classification, removal of `.old`/`.bak`/`obsolete` filename incompatibility checks, `NamedTempFile::new_in` + `persist_noclobber`, `COM¹`/`LPT¹` blocking, scripted `.luau` consent, `runner.rs` opt-in injection, and MK `c9733fa` `exjin-pulse` field parsing.
- **Native Rust compilation (`cargo test`):** **Not executed in this Linux sandbox** (`webkit2gtk-4.1` and cached crates `serde`/`sha2`/`regex`/`tempfile` are absent, and tool installation is disallowed). Must run `cargo test` on the Windows build host prior to release.
- **Unresolved limitations:** DXGI live `sharedGpuMemoryBytes` / `driverReportedBudgetBytes` / `generatedFps` / `fgMeasuredOverheadMb` stay `Unavailable` until MK emits them in `EXJIN_TELEMETRY=1`; PortWatch remains read-only (no verified API spec bundled); release provenance attestations remain proposed in `docs/security/RELEASE_PROVENANCE_PROPOSAL.md` (`.github/workflows/` untouched).
- **Restricted files untouched:** Zero edits to `crates/larp-gpu/`, `shaders/`, `.github/workflows/`, `package.json`, `tauri.conf.json`, `Cargo.toml`, or `capabilities/main.json`.
