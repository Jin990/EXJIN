# EXJIN — Public CI Release Provenance & Attestation Proposal

> **Status:** Proposal only — no `.github/workflows/` files were modified and no GitHub Actions runs were triggered in v0.1.10.  
> **Prepared by:** Antigravity_FK  
> **Target Repository:** `Jin990/EXJIN` (release publishing) after integration review in `ss-kit/EXJIN-Test`.

---

## 1. Objectives
1. Make every published `exjin-win64.zip` cryptographically traceable to a specific public commit and workflow run in `Jin990/EXJIN`.
2. Eliminate mutable GitHub Action tag drift across all CI workflows.
3. Publish machine-readable dependency inventories (SBOMs) alongside every release.
4. Keep the Windows updater simple and offline-friendly (`SHA256SUMS.txt` always remains enforced, with optional attestation validation layered on top).

---

## 2. Full Commit-SHA Pinning
Every `uses:` reference in `.github/workflows/` should be pinned to its immutable 40-character SHA with a human-readable version comment:

- `actions/checkout` (currently mixed: SHA-pinned on lines 31 & 68, mutable `@v4` on lines 328 & 349 of `exjin-build.yml`)
- `actions/setup-node` (currently mutable `@v4` on lines 78 & 352 of `exjin-build.yml`)
- `actions/upload-artifact` (currently mutable `@v4` on lines 198, 206, 310)
- `actions/download-artifact` (currently mutable `@v4` on line 385)
- `actions/github-script` (currently mutable `@v7` in `issue-logs-check.yml` and `anti-malware-comments.yml`)

Enable Dependabot (`package-ecosystem: github-actions`) on `Jin990/EXJIN` to propose reviewed SHA bumps automatically.

---

## 3. Build Provenance & Artifact Attestations
Add minimal permissions (`id-token: write`, `attestations: write`, `contents: read`) **only** to the final release-packaging job:

```yaml
- name: Attest EXJIN release archive
  uses: actions/attest-build-provenance@<PINNED_SHA>
  with:
    subject-path: |
      dist/exjin-win64.zip
      dist/SHA256SUMS.txt
```

This produces a signed SLSA Build Level 2/3 Sigstore bundle verifiable by any user via:

```bash
gh attestation verify exjin-win64.zip --repo Jin990/EXJIN
```

On the launcher side, `launcher/src/exjin/update-guard.ts` already includes `validateProvenanceUrl()`, restricting any future attestation link strictly to `https://github.com/Jin990/EXJIN/attestations/...`.

---

## 4. Dependency Inventories (SBOM) & License Records
Generate and attach two CycloneDX / JSON inventories to each release:

1. **Rust workspace SBOM:** `cargo cyclonedx --format json --output-cdx sbom-rust.cdx.json` (covering `launcher/src-tauri` and runtime crates).
2. **Launcher frontend inventory:** `pnpm licenses list --json > sbom-frontend-licenses.json` plus lockfile hash.
3. **Upstream reference verification:** Retain the existing SHA-256 verification of the upstream VODKA v0.9.2 reference archive in `exjin-build.yml`, and include a `ATTRIBUTION.md` / `LICENSE` copy inside `exjin-win64.zip` to preserve GPL-3.0-or-later compliance.

---

## 5. Package Checksum & Release Asset Contract
Every release on `Jin990/EXJIN` must publish:

- `exjin-win64.zip`
- `SHA256SUMS.txt` (exact lowercase 64-hex SHA-256, GNU format `<hash>  exjin-win64.zip`, covering `exjin-win64.zip` and optional SBOM files)
- `sbom-rust.cdx.json` (proposed)
- `sbom-frontend-licenses.json` (proposed)
- GitHub Attestation bundle (via `actions/attest-build-provenance`)

Optional **Beta** releases (`vX.Y.Z-beta.N`) must be marked `prerelease: true` on GitHub so Stable-channel users never receive them.

---

## 6. Explicit Rollback & Failure Guarantee
- Rollback always requires explicit user confirmation and verifies `SHA256SUMS.txt` against `Jin990/EXJIN`.
- Failed downloads, interrupted streams, or checksum mismatches refuse installation and leave `settings.ini`, `launcher-config.json`, `profiles/`, `saves/`, `shaders/cache/`, `pipeline_cache/`, and `mods/` untouched.

---

## 7. Implementation Ownership
- **ChatGPT / Project Owner:** Review and apply workflow changes to `.github/workflows/` on a dedicated CI PR once approved.
- **Antigravity_MK:** Optional Rust-side attestation verification helper and removal/fencing of legacy `git.gtahub.st` constants in `updater.rs`.
- **Antigravity_FK:** Frontend `update-guard.ts` policy (implemented in v0.1.10), Beta opt-in UI disclosure, and attestation badge display once CI publishes attestations.
