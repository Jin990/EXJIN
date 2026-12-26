# ExVodka 0.1.2

ExVodka is an unofficial experimental fork of VODKA v0.9.2 by **skuza and the original contributors**. The goal is to improve compatibility, performance and stability without replacing your existing VODKA installation. No game files are included. This is not affiliated with the original project or the game's publisher.

**License:** [GPL-3.0-or-later](LICENSE). The original source and notices are preserved in the [upstream snapshot](https://github.com/Jin990/ExVodka/tree/vodka-v0.9.2-original). Changes are available in this repository. Original credits and third-party licenses remain applicable.

## Requirements

- Windows 10/11 (64-bit), x86-64-v3 CPU with AVX2.
- NVIDIA RTX or AMD Radeon RX 6000+; upstream recommends at least 8 GB VRAM. AMD support is experimental.
- Direct3D 12, Shader Model 6.6, Resource Binding Tier 3; hardware ray tracing requires DXR.
- Microsoft Edge WebView2 and Direct3D 12 Agility SDK. Optional upscaling and controller runtimes are managed by the launcher.
- Your own lawfully obtained compatible title files and sufficient free storage.

## Download and install

1. Open [ExVodka Releases](https://github.com/Jin990/ExVodka/releases). This private repository requires authorized GitHub access. **No verified ExVodka installer is available yet.**
2. When a tested release is available, download ExVodka-Setup.exe and SHA256SUMS.txt from that release. Check the SHA-256 using `Get-FileHash .\ExVodka-Setup.exe -Algorithm SHA256`.
3. Install to the dedicated `%LOCALAPPDATA%\ExVodka` directory. Launch **ExVodka**, select your game folder, and configure settings for your own hardware.
4. Keep ExVodka's data, cache, settings and bindings separate. Copy saves rather than sharing writable save directories. Do not install into the original VODKA or game folder.

ExVodka uses manual updates from its own repository. The original auto-updater is disabled to prevent cross-installation. Windows build, installer isolation, and gameplay tests are pending. Do not use unverified builds with your original installation.

## Build from source

Use the pinned Rust toolchain, Visual Studio C++ build tools and Windows SDK, Node.js 24, pnpm 11.21.0, DXC and NSIS. Run `scripts/build-release.ps1` from a clean checkout, or use the manual GitHub Actions build once free runner quota is confirmed.


### Windows reference build (0.1.2)

ExVodka is a GPL-3.0 fork with independent launcher branding and settings. Its Windows reference build uses the original VODKA v0.9.2 runtime (renamed on disk only) and original replacement shaders from the upstream ZIP with SHA-256 `8661734d7297ecf32f295c882f81f193d0ed5b208aa2a840608133d46a92fb3c`. The original upstream core retains its own internal v0.9.2 version and attribution. The ExVodka launcher is compiled from this checkout. The imported upstream source is retained in the repository history. A match of core and shader-pack hashes is not a gameplay qualification. Do not distribute the private test build until corresponding-source provenance and runtime tests are complete.

To reproduce with the verified archive locally: ` .\\scripts\\build-release.ps1 -ReferenceZip <path-to-verified-zip> `.
