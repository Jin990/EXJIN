# ExVodka 0.1.3

ExVodka is an unofficial experimental fork of VODKA v0.9.2 by **skuza and the original contributors**. The goal is to improve compatibility, performance and stability without replacing your existing VODKA installation. No game files are included. This is not affiliated with the original project or the game's publisher.

**License:** [GPL-3.0-or-later](LICENSE). The original source and notices are preserved in the [upstream snapshot](https://github.com/Jin990/ExVodka/tree/vodka-v0.9.2-original). Changes are available in this repository. Original credits and third-party licenses remain applicable.

## Requirements

- Windows 10/11 (64-bit), x86-64-v3 CPU with AVX2.
- NVIDIA RTX or AMD Radeon RX 6000+; upstream recommends at least 8 GB VRAM. AMD support is experimental.
- Direct3D 12, Shader Model 6.6, Resource Binding Tier 3; hardware ray tracing requires DXR.
- Microsoft Edge WebView2 and Direct3D 12 Agility SDK. Optional upscaling and controller runtimes are managed by the launcher.
- Your own lawfully obtained compatible title files and sufficient free storage.

## Download and install

1. Open [ExVodka Releases](https://github.com/Jin990/ExVodka/releases). Private drafts require authorized GitHub access. Public releases are listed under Latest. Download only the package for the intended version.
2. When a tested release is available, download ExVodka-Setup.exe and SHA256SUMS.txt from that release. Check the SHA-256 using `Get-FileHash .\ExVodka-Setup.exe -Algorithm SHA256`.
3. Install to the dedicated `%LOCALAPPDATA%\ExVodka` directory. Launch **ExVodka**, select your game folder, and configure settings for your own hardware.
4. Keep ExVodka's data, cache, settings and bindings separate. Copy saves rather than sharing writable save directories. Do not install into the original VODKA or game folder.

ExVodka checks its own GitHub releases in the launcher. Public stable releases need no GitHub account or CLI. Private test drafts use an authenticated GitHub CLI. Updates verify SHA-256 and paired executable versions; they preserve the data, cache, settings and runtime folders. Never update an original Vodka installation with ExVodka packages.

## Build from source

Use the pinned Rust toolchain, Visual Studio C++ build tools and Windows SDK, Node.js 24, pnpm 11.21.0, DXC and NSIS. Run `scripts/build-release.ps1` from a clean checkout, or use the manual GitHub Actions build once free runner quota is confirmed.


### Windows builds and release qualification

ExVodka is a GPL-3.0 fork with independent launcher branding and settings. Version 0.1.2 was a byte-identical upstream core reference; version 0.1.3 rebuilds the runtime from this source with independent branding, and packages the 184 original replacement shaders from the upstream ZIP with SHA-256 `8661734d7297ecf32f295c882f81f193d0ed5b208aa2a840608133d46a92fb3c`. Original upstream attribution is retained. Both ExVodka executables are compiled from this checkout for 0.1.3. The runtime is not byte-identical to the old executable; driver cache warm-up and gameplay must be tested. The imported upstream source is retained in the repository history. A match of core and shader-pack hashes is not a gameplay qualification. Do not distribute the private test build until corresponding-source provenance and runtime tests are complete.

To reproduce with the verified archive locally: ` .\\scripts\\build-release.ps1 -ReferenceZip <path-to-verified-zip> -RebuildReferenceCore `.

Release workflow: a new version is a draft by default. Test it first, then publish that draft using GitHub Releases and select **Set as the latest release**. Future builds derive their release tag from the launcher version rather than a hardcoded version. Do not publish an unqualified build.
