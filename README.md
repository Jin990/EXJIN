# EXJIN

[Latest release](https://github.com/Jin990/EXJIN/releases/latest) · [Report an issue](https://github.com/Jin990/EXJIN/issues)

EXJIN (formerly EX Vodka) is an unofficial experimental fork of VODKA v0.9.2 by **skuza and the original contributors**. The goal is to improve compatibility, performance and stability without replacing your existing VODKA installation. No game files are included. This is not affiliated with the original project or the game's publisher.

**License:** [GPL-3.0-or-later](LICENSE). The original source and notices are preserved in the [upstream snapshot](https://github.com/Jin990/EXJIN/tree/vodka-v0.9.2-original). Changes are available in this repository. Original credits and third-party licenses remain applicable.

## Current stable release — v0.1.4 (ExVodka)

The current stable release line is **v0.1.4**, published under the legacy ExVodka identity. It is the recommended existing release for users who want to try EXJIN without installing the experimental v0.1.5 candidate. [Download v0.1.4](https://github.com/Jin990/EXJIN/releases/tag/v0.1.4).

### Budget gaming laptop — owner-reported gameplay test

| Test hardware / metric | Observed result |
| --- | --- |
| GPU | NVIDIA GeForce RTX 3050 Laptop GPU (6 GB VRAM) |
| CPU | Intel Core i5-13420H |
| System RAM | 16 GB |
| Real rendering FPS (before frame generation) | Approximately 14–22 FPS |
| Observed VRAM consumption | Below 4.5 GB during the reported test |

The project owner tested gameplay on this budget gaming laptop and reported that the release was working. The results demonstrate that playable operation is possible on this configuration despite its VRAM being below the upstream recommendation. These are owner-reported observations, not independently reproduced benchmarks or a guarantee for all low-end systems. Exact test duration, scene selection, driver version, graphics settings and frame-generation output were not recorded for this report. The VRAM figure is an observation, not a guaranteed maximum in every scene.

The stable designation refers to the existing release channel and reported working configuration, not a guarantee of crash-free gameplay. The upcoming v0.1.5 rebrand remains under validation and is not covered by these results.

## Development status — experimental testing launcher

> **EXJIN is still in active development and is not fully optimized.** You may experience stuttering, FPS drops, shader compilation delays, graphical glitches, startup failures or crashes. Performance varies by hardware, drivers and settings. We are working to improve stability, compatibility and performance over time.

The current goal is to retain the original VODKA rendering behavior and settings while developing independent launcher branding and updates. This is not a claim of improved FPS or complete feature parity. GPUs with 6 GB VRAM are below the upstream recommendation and may experience additional memory pressure.

## Features

- Premium graphite and ice-blue launcher, unified F9 performance and F10 settings overlays, and a new XJ icon.
- Independent launcher, configuration and release channel.
- Graphics profiles, shader preparation, performance diagnostics and controller configuration inherited from upstream.
- Support for compatible DLSS, XeSS and FSR options, subject to hardware and runtime availability.
- In-launcher release checking and checksum-verified updates.

## Feedback and known limitations

Please report reproducible issues through [GitHub Issues](https://github.com/Jin990/EXJIN/issues). Include your EXJIN version, GPU, driver, RAM, settings, reproduction steps and sanitized diagnostics. Do not upload game files, private information or saves. Community testing and constructive feedback are welcome.

## Platform support and release status

**Windows 10/11 (64-bit) is the primary development and testing platform.** Linux is a secondary compatibility target; native launcher and gameplay qualification are still in progress. macOS is not currently supported.

EXJIN is the new project identity. The v0.1.5 rebrand is being validated in [pull request #1](https://github.com/Jin990/EXJIN/pull/1). Until that candidate is qualified, existing releases retain their original legacy filenames and installation instructions. Do not rename legacy executables or install an unverified candidate.

## Requirements

- Windows 10/11 (64-bit), x86-64-v3 CPU with AVX2.
- NVIDIA RTX or AMD Radeon RX 6000+; upstream recommends at least 8 GB VRAM. AMD support is experimental.
- Direct3D 12, Shader Model 6.6, Resource Binding Tier 3; hardware ray tracing requires DXR.
- Microsoft Edge WebView2 and Direct3D 12 Agility SDK. Optional upscaling and controller runtimes are managed by the launcher.
- Your own lawfully obtained compatible title files and sufficient free storage.

## Download and install

1. Open [EXJIN Releases](https://github.com/Jin990/EXJIN/releases). Private drafts require authorized GitHub access. Public releases are listed under Latest. Download only the package for the intended version.
2. When a tested release is available, download EXJIN-Setup.exe and SHA256SUMS.txt from that release. Check the SHA-256 using `Get-FileHash .\EXJIN-Setup.exe -Algorithm SHA256`.
3. Install to the dedicated `%LOCALAPPDATA%\EXJIN` directory. Launch **EXJIN**, select your game folder, and configure settings for your own hardware.
4. Keep EXJIN's data, cache, settings and bindings separate. Copy saves rather than sharing writable save directories. Do not install into the original VODKA or game folder.

EXJIN checks its own GitHub releases in the launcher. Public stable releases need no GitHub account or CLI. Private test drafts use an authenticated GitHub CLI. Updates verify SHA-256 and paired executable versions; they preserve the data, cache, settings and runtime folders. Never update an original Vodka installation with EXJIN packages.

### Upgrading from EX Vodka 0.1.4 or earlier

**One-time manual transition:** the v0.1.4 updater requires `exvodka-win64.zip` and the old executable names and cannot install an EXJIN-named archive. Do not rename the new archive or executables to bypass that check. After the validated v0.1.5 release is published, download `exjin-win64.zip` and `SHA256SUMS.txt` from this repository and verify the ZIP checksum first. Future EXJIN releases use the EXJIN updater.

Close the old launcher and runtime before extracting the verified EXJIN release in the same isolated install directory. The new pair is `exjin.exe` and `exjin-launcher.exe`; open the latter. Existing portable configs, profiles, settings, data and cache paths remain in place, and the launcher checks the build stamp before selecting the renamed sibling runtime. After testing the new pair, remove the obsolete `exvodka.exe` and `exvodka-launcher.exe` yourself if desired. Do not rename or remove data/cache folders. No EXE backup is required. Version 0.1.4 and earlier remain in GitHub Releases and must be restored manually because their executable names differ. If reverting, select the matching old runtime in the old launcher.

Fresh installations use `%LOCALAPPDATA%\\EXJIN`; upgrades of the legacy installer retain its existing folder. Internal legacy configuration filenames and app identifiers are intentionally retained to preserve settings and rollback compatibility.

## Credits and disclaimer

EXJIN is an independent community fork. Full credit goes to skuza and the original VODKA contributors for the upstream engine and launcher. Existing copyright, attribution and third-party license notices remain applicable. Third-party components are subject to their respective licenses.

EXJIN is not affiliated with or endorsed by Rockstar Games, Take-Two, NVIDIA, AMD, Intel, Microsoft or the original VODKA project. The software is provided without warranty under its applicable licenses.

## Build from source

Use the pinned Rust toolchain, Visual Studio C++ build tools and Windows SDK, Node.js 24, pnpm 11.21.0, DXC and NSIS. Run `scripts/build-release.ps1` from a clean checkout, or use the manual GitHub Actions build once free runner quota is confirmed.


### Windows builds and release qualification

EXJIN is a GPL-3.0 fork with independent launcher branding and settings. Version 0.1.2 was a byte-identical upstream core reference; version 0.1.3 rebuilds the runtime from this source with independent branding, and packages the 184 original replacement shaders from the upstream ZIP with SHA-256 `8661734d7297ecf32f295c882f81f193d0ed5b208aa2a840608133d46a92fb3c`. Original upstream attribution is retained. Since 0.1.3 both executables are compiled from source; v0.1.5 changes their filenames and the visual identity, not rendering settings. The runtime is not byte-identical to the old executable; driver cache warm-up and gameplay must be tested. The imported upstream source is retained in the repository history. A match of core and shader-pack hashes is not a gameplay qualification. Do not distribute the private test build until corresponding-source provenance and runtime tests are complete.

To reproduce with the verified archive locally: ` .\\scripts\\build-release.ps1 -ReferenceZip <path-to-verified-zip> -RebuildReferenceCore `.

Release workflow: a new version is a draft by default. Test it first, then publish that draft using GitHub Releases and select **Set as the latest release**. Future builds derive their release tag from the launcher version rather than a hardcoded version. Do not publish an unqualified build.
