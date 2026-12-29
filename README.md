# EXJIN

[Latest stable release](https://github.com/Jin990/EXJIN/releases/latest) · [Report an issue](https://github.com/Jin990/EXJIN/issues)

EXJIN (formerly EX Vodka) is an unofficial experimental fork of VODKA v0.9.2 by **skuza and the original contributors**. The goal is to improve compatibility, performance and stability without replacing your existing VODKA installation. No game files are included. This is not affiliated with the original project or the game's publisher.

**License:** [GPL-3.0-or-later](LICENSE). The original source and notices are preserved in the [upstream snapshot](https://github.com/Jin990/EXJIN/tree/vodka-v0.9.2-original). Changes are available in this repository. Original credits and third-party licenses remain applicable.

## v0.1.8 Beta — Premium UI & Performance Update

The current development version is **v0.1.8 Beta**. See the [complete beta notes, known issues, hardware results and recommended settings](docs/releases/v0.1.8-beta.md). Download the beta manually from [Releases](https://github.com/Jin990/EXJIN/releases) once its checked binary assets are available. The stable channel remains [v0.1.4 (legacy ExVodka)](https://github.com/Jin990/EXJIN/releases/tag/v0.1.4).

**Experimental pre-release.** The automated integration workflow completed successfully, but a Windows software-rendering (WARP) diagnostic reproduced an access violation (`c0000005`) in the Microsoft D3D software shader compiler. This remains unresolved; CI did not validate physical GPU gameplay. Physical gameplay testing has been limited to one Windows laptop. It is not a stable performance or compatibility guarantee.

## What's new

- Redesigned launcher dashboard and navigation, metallic EXJIN branding, eight glass themes, palette customization and accessibility controls.
- Six graphics tiers and Custom controls, including an optional RTX 6 GB profile; no automatic startup tuning.
- F9 and F10 overlay polish, improved percentage and pending-setting readback.
- More reliable preset/configuration persistence and an updater restricted to the official Jin990/EXJIN repository.
- Additional frame-time, CPU scheduling and VRAM-pressure diagnostics, plus opt-in hybrid CPU scheduling support. No claim of a measured universal FPS gain.
- Original replacement shader tree preserved; compatible existing EXJIN shader and pipeline caches can be reused.

## Owner-reported gameplay testing (29 December 2026)

| Hardware | Configuration |
| --- | --- |
| GPU | NVIDIA GeForce RTX 3050 Laptop, 6 GB VRAM |
| CPU | Intel Core i5-13420H |
| RAM | 16 GB DDR5-4800 |
| OS / driver | Windows 11 / NVIDIA 621.47 |
| Output resolution | 1680 × 1050 |
| Console / upscaler | Series S / DLSS Performance, model K |

| Observation | XeSS 2× FG | FG off |
| --- | --- | --- |
| Native FPS while driving | ~14–21 | ~16–22 |
| Displayed FPS, sampled XeSS logs | ~36–43 | Native FPS |
| Observed dedicated VRAM | ~4.9–5.1 GB | ~3.9–4.2 GB |
| Observed real frame time | ~47–68 ms | ~45–62 ms |

These are short, owner-reported playtests and diagnostic excerpts, not matched-scene benchmarks. One FG-off stationary observation reached 26 native FPS. Frame generation does not increase native simulation/rendering FPS. The earlier aggressive RTX 6 GB preset reached about 5.6 GB VRAM. VRAM readings are not hard caps.

## Known issues and workarounds

- The Windows CI software-rendering diagnostic reproduced a shader-compiler access violation (`c0000005`, `d3d10warp`). This does not establish a physical GPU crash, but the issue is unresolved; the successful overall workflow is not stable-release qualification.

- Widespread distant texture flickering was observed with Max FPS, Performance and RTX 6 GB presets. Resetting advanced Engine Overrides to **Console/default**, then using manual settings, substantially reduced it in the reported tests. The exact trigger is still under investigation.
- Vegetation shimmer was observed with XeSS 2×; it was not observed in a subsequent FG-off run. Distant trees can still look like flat imposters, and textures and objects may stream slowly while driving.
- Dull textures, excessive sunlight/headlight glare, high memory usage, low native FPS, occasional pipeline stalls and longer frame intervals are still possible. The logs showed deferred-rendering waits and RAM pressure; these are investigation leads, not proven fixes.
- Linux has automated build validation but has not received equivalent physical gameplay testing. Other GPU models, AMD and Intel GPU performance and stability are not established by the laptop test.

## Recommended starting settings

Use manual settings, not the aggressive preset buttons, if flickering appears. Stop the game, open **Settings → Advanced → Engine Overrides**, reset that section, and set the options below. Restart the game after changing startup graphics options.

| Setting | Tested: RTX 3050 6 GB | Suggested: 8 GB GPU | Suggested: high-end 12–16+ GB GPU |
| --- | --- | --- | --- |
| Console profile | Series S | Series S initially; try X with headroom | Series X |
| Output resolution | 1680 × 1050 | 1920 × 1080 | 2560 × 1440 initially |
| Upscaler | DLSS Performance, K | DLSS Balanced or supported equivalent | DLSS Quality or supported equivalent |
| Texture detail | 1 level down | Full, reduce if memory pressure | Full |
| Texture sharpness | Sharp | Sharp; try Soft if shimmering | Sharp; try Soft if shimmering |
| 16× anisotropic filtering | On | On | On |
| Draw distance | 60% | 80% | 100% |
| Pedestrians / traffic | 25% / 25% | 50% / 50% | 75–100% / 75–100% |
| Frame generation | Off initially; XeSS 2× optional | Off initially; optional supported 2× | Off initially; optional supported 2× |
| Ray reconstruction | Off | Off initially | Off initially; optional if supported |
| Engine Overrides / manual texture bias | Console/default / 0 | Console/default / 0 | Console/default / 0 |
| Launcher texture LOD bias | Default | Default | Default |
| Shader preparation / on-demand compilation | Full / Off | Full / Off | Full / Off |
| VRAM / streaming budgets | Default | Default | Default |

The 8 GB and high-end columns are untested suggestions, not guaranteed performance figures or automatic profiles. Use the hardware-supported upscaler and frame generator (DLSS on compatible NVIDIA RTX hardware, alternatives where supported). Increase settings gradually while monitoring native FPS, memory headroom and visual stability. For 4 GB GPUs this beta is not recommended without further testing. Leave other options at their defaults; the measured laptop profile also used Reflex Boost, a 30 FPS target, five subrender workers, 16 MiB texture cache and gamma 20. Gamma 20 is a test detail, not a fix for lighting.



## Download and installation

1. Open [EXJIN Releases](https://github.com/Jin990/EXJIN/releases). Choose v0.1.8 Beta when its checked release assets are published; the stable/latest link intentionally remains separate.
2. Download `EXJIN-Setup.exe` or `exjin-win64.zip` and `SHA256SUMS.txt` for the selected beta. Verify the downloaded file with `Get-FileHash -Algorithm SHA256 -Path <downloaded-file>`. Older legacy releases use their own original asset names.
3. Install into the dedicated EXJIN application directory (default `%LOCALAPPDATA%\\EXJIN`), not the original VODKA installation or title directory. Select your own legally obtained compatible files.
4. Keep EXJIN data, settings, saves, bindings and caches separate from other launchers. Preserve compatible EXJIN shaders and pipelines when updating; do not delete them unnecessarily. Do not replace a running installation.

The Windows updater checks only published stable releases in the official repository; GitHub pre-releases are manual opt-in and do not supersede the stable update channel. Linux uses the manual update path.

## Platform support and requirements

Windows 10/11 (64-bit) is primary. Linux is a secondary compatibility target; automated portable/native validation is not physical gameplay qualification. macOS is not currently supported.

- Windows 10/11 (64-bit), x86-64-v3 CPU with AVX2.
- NVIDIA RTX or AMD Radeon RX 6000+; upstream recommends at least 8 GB VRAM. AMD support is experimental.
- Direct3D 12, Shader Model 6.6, Resource Binding Tier 3; hardware ray tracing requires DXR.
- Microsoft Edge WebView2 and Direct3D 12 Agility SDK. Optional upscaling and controller runtimes are managed by the launcher.
- Your own lawfully obtained compatible title files and sufficient free storage.

## Feedback

Please report reproducible issues through [GitHub Issues](https://github.com/Jin990/EXJIN/issues), including the EXJIN version, GPU, driver, RAM, graphics settings and sanitized diagnostics. Do not upload title files, personal information, caches or saves. See the [beta notes](docs/releases/v0.1.8-beta.md) for the full limitations and upcoming work.

## Credits and disclaimer

EXJIN is an independent community fork. Full credit goes to skuza and the original VODKA contributors for the upstream engine and launcher. Existing copyright, attribution and third-party license notices remain applicable. Third-party components are subject to their respective licenses.

EXJIN is not affiliated with or endorsed by Rockstar Games, Take-Two, NVIDIA, AMD, Intel, Microsoft or the original VODKA project. The software is provided without warranty under its applicable licenses.

## Build from source

Use the pinned Rust toolchain, Visual Studio C++ build tools and Windows SDK, Node.js 24, pnpm 11.21.0, DXC and NSIS. Run `scripts/build-release.ps1` from a clean checkout, or use the manual GitHub Actions build once free runner quota is confirmed.


### Source provenance and release qualification

The v0.1.8 beta source is a verified snapshot of integration commit `ea0737b2bbe62bc071a26c2dca23f248f589679b` (FK and MK integration contributions), with public documentation updated. All source/build inputs are preserved from that tested revision; private handover documentation is excluded. The original upstream source and credits remain in repository history. The integration workflow completed successfully for that revision, including Linux portable, native launcher and offline jobs; Windows GPU tests passed but a separate WARP diagnostic reproduced an access violation. Only limited Windows hardware gameplay testing has been performed. No universal hardware or stable-release qualification is claimed.

The original replacement shader tree remains unchanged, including the 184 packaged original replacement shaders from the verified upstream reference ZIP. Build from a clean checkout using the documented scripts and verified reference input. The production workflow creates drafts only; do not bypass checksum, package or human review gates. Publish a reviewed beta as a pre-release, never as Latest; stable promotion requires separate qualification.

