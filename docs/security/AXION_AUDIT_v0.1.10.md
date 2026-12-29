# EXJIN v0.1.10 — AXION Security Capability Audit

> **Prepared by:** Antigravity_FK (Lead UI & Frontend Engineer)  
> **Baseline:** `exjin-v0.1.9-integration` (`27480f1879437121edcfd3a53090baa34cb3c44e`)  
> **Note on input artifact:** No raw AXION scan output file is committed inside `ss-kit/EXJIN-Test`. Accordingly, this audit inspects the 8 real launcher security and capability surfaces directly from source rather than speculating about unseen AXION findings. When the raw AXION report is supplied, map each alert ID directly to the relevant section below.

---

## Summary Table (8 Capability Surfaces)

| # | Capability Surface | Classification | Primary Safeguard in Repo | Actionable Gap / Recommendation |
|---|---|---|---|---|
| 1 | **Process execution & launching** | Legitimate, safeguarded | Rust `process` module launches only user-configured `larp_exe` / game executables; frontend has zero `shell` Tauri plugin permission. | Verify `larp_exe` path integrity and keep Tauri shell plugin absent from `capabilities/main.json`. |
| 2 | **Filesystem access & dialog scoping** | Legitimate, safeguarded | `capabilities/main.json` allows only `dialog:allow-open` and `dialog:allow-save` (no arbitrary `fs:*` plugin permissions). All writes go through Rust commands with path validation. | Keep `fs:*` capabilities excluded; add explicit IPC for selective cache cleanup once MK/ChatGPT approve the contract. |
| 3 | **External URL opening (`COMMUNITY_LINKS`)** | Legitimate, safeguarded | `launcher/src-tauri/src/main.rs` restricts `open_link` to a static `COMMUNITY_LINKS` allowlist (now including `("support", "https://buymeacoffee.com/jin990")`). | Reject any non-allowlisted URL at the Rust layer (already enforced); never pass arbitrary frontend URLs to OS shell openers. |
| 4 | **Self-updater HTTPS & redirects** | Safeguarded with legacy residue | `launcher/src-tauri/src/updater/github.rs` pins `OFFICIAL_REPO = "repos/Jin990/EXJIN"`, enables `https_only(true)`, restricts asset redirects (max 3 hops) to `release-assets.githubusercontent.com` and `objects.githubusercontent.com`, rejects prereleases, and enforces `SHA256SUMS.txt` + exact size + SHA-256. | **Action item:** Remove or clearly fence legacy `git.gtahub.st` constants in `launcher/src-tauri/src/updater.rs:41-43` (and `benchmark.rs:34`) so dead upstream endpoints cannot be misconstrued as active release sources. |
| 5 | **Webview CSP & Tauri IPC permissions** | Legitimate, safeguarded | `launcher/src-tauri/tauri.conf.json` enforces `default-src 'self'; style-src 'self' 'unsafe-inline'; style-src-attr 'unsafe-inline'; connect-src ipc: http://ipc.localhost`. `capabilities/main.json` lists 9 minimal permissions only. | Note `'unsafe-inline'` for `style-src` / `style-src-attr` supports dynamic theme tokens and inline progress widths; script execution remains strictly `'self'`. |
| 6 | **Native mod / DLL handling** | Legitimate, safeguarded | `launcher/src-tauri/src/mods.rs` never loads or executes mods inside the launcher, validates `safe_name()` (rejects path traversal, control chars, trailing dot/space, reserved Windows device names `CON`/`PRN`/`AUX`/`NUL`/`COM1-9`/`LPT1-9`), and rejects symlinks/junctions via `symlink_metadata` / `FILE_ATTRIBUTE_REPARSE_POINT`. | Keep automated execution prohibited. New `launcher/src/exjin/mod-safety.ts` enforces allowlisted extensions, 128 MiB cap, SHA-256 check when supplied, and explicit user consent before import. |
| 7 | **Diagnostics & privacy redaction** | Legitimate, partially covered | `launcher/src/exjin/diagnostics-bench.ts` redacts Windows/POSIX home paths, user tokens, email addresses, and GitHub/Bearer secrets before exporting benchmark reports. | Apply consistent redaction review to all exported support bundles before public issue submission. |
| 8 | **CI workflow supply chain** | **Actual hardening gap** | Some steps in `.github/workflows/exjin-build.yml` and `pr-queue.yml` pin commit SHAs, and the build verifies the upstream VODKA v0.9.2 ZIP SHA-256. | **Real finding:** Several workflow steps still use mutable tags (`actions/setup-node@v4` at `exjin-build.yml:78,352`, `actions/upload-artifact@v4` at `198,206,310`, `actions/checkout@v4` at `328,349`, `actions/download-artifact@v4` at `385`, `actions/github-script@v7` in `issue-logs-check.yml:21` and `anti-malware-comments.yml:20`). See `RELEASE_PROVENANCE_PROPOSAL.md`. |

---

## Findings Classification

### Actual Vulnerabilities / Hardening Gaps (Require Follow-Up)
1. **Unpinned mutable GitHub Action tags** across `.github/workflows/exjin-build.yml`, `issue-logs-check.yml`, and `anti-malware-comments.yml`. Pin every action to a full 40-character commit SHA.
2. **Legacy upstream updater constants** (`git.gtahub.st`) remain in `launcher/src-tauri/src/updater.rs:41-43` and `launcher/src-tauri/src/benchmark.rs:34`. Even where inactive in the GitHub updater path, keeping them confuses static scanners and reviewers.
3. **No release provenance attestation verification yet** — `updater/github.rs` validates `SHA256SUMS.txt` over HTTPS from `Jin990/EXJIN`, which is strong against transit tampering, but lacks Sigstore/SLSA attestation verification tying binaries to a specific CI workflow run.

### Legitimate Capabilities (Not Vulnerabilities)
- Launching `exjin.exe` / game executables (`start_process`).
- File-picker dialogs (`dialog:allow-open` / `dialog:allow-save`).
- Reading and renaming `.dll` / `.asi` / `.luau` mod files without executing them.
- Opening static allowlisted HTTPS links (`COMMUNITY_LINKS`).
- Dynamic theme CSS tokens (`style-src 'unsafe-inline'` without weakening `script-src`).

---

## Non-Modification Confirmation
This audit was read-only with respect to `.github/workflows/`, `crates/larp-gpu/`, and `updater/github.rs`. The only `main.rs` change in v0.1.10 is adding the explicitly requested allowlisted link `("support", "https://buymeacoffee.com/jin990")` to `COMMUNITY_LINKS`.
