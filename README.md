# EXJIN

[![Latest public release](https://img.shields.io/github/v/release/Jin990/EXJIN?label=public%20release)](https://github.com/Jin990/EXJIN/releases/latest) [![Windows x64](https://img.shields.io/badge/platform-Windows%20x64-blue)](https://github.com/Jin990/EXJIN/releases) [![GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

[Download EXJIN v0.1.14 Beta](https://github.com/Jin990/EXJIN/releases/tag/v0.1.14) · [v0.1.14 source](https://github.com/Jin990/EXJIN/tree/7052b8ec69e39a4015767db6c055eb5438fb3f6b) · [Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md) · [Report an issue](https://github.com/Jin990/EXJIN/issues/new/choose)

EXJIN is an experimental open-source PC compatibility layer and launcher that began with VODKA v0.9.2 by **skuza and the original contributors**. Since then, EXJIN has gradually evolved through its own launcher interface, graphics controls, streaming and rendering improvements, FPS and frame-pacing investigations, memory management and VRAM optimization. The goal is consistent visual quality and playable performance across budget and high-end hardware, including 6 GB VRAM GPUs. EXJIN is maintained as a separate installation and release channel. No game files are included; this project is not affiliated with the title's publisher.

**License:** [GPL-3.0-or-later](LICENSE). The original source and notices are preserved in the [upstream snapshot](https://github.com/Jin990/EXJIN/tree/vodka-v0.9.2-original). The v0.1.14 build revision is available in this repository; older binary releases still require source reconciliation. Original credits and third-party licenses remain applicable.

## v0.1.14 Beta — Frame Pacing, Streaming & Advanced Settings

**Published 31 December 2026 · Latest public Windows release · experimental Beta.** Build validated and owner-playtested on 31 December 2026. [Download EXJIN v0.1.14 Beta](https://github.com/Jin990/EXJIN/releases/tag/v0.1.14). GitHub marks this as a regular Latest release, so the existing updater can offer it; stable hardware qualification and end-to-end update/restart verification remain pending. The v0.1.14 recovery build `7052b8ec69e3-20261231071826` was produced from [the exact public source revision](https://github.com/Jin990/EXJIN/tree/7052b8ec69e39a4015767db6c055eb5438fb3f6b) on branch `exjin-v0.1.14-recovery`. [Successful consolidated validation](https://github.com/Jin990/EXJIN/actions/runs/52921233210); the earlier cancelled integration run is not this build.

### Changes in v0.1.14

- Opt-in deadline-aware streaming, bounded frame-pacing and memory policies with requested/effective diagnostics; baseline defaults and native frame accounting retained.
- Advanced Test Settings now houses experimental controls; simplified Control Center, contextual descriptions, phase classification and bottleneck-aware advice.
- Separate adapter memory from internal title-pool allocations; improved XeSS presentation and GPU timing diagnostics.
- Recovery patch corrects pacing/controller precedence, protects host RAM when GPU budget is unknown, bounds and sanitizes diagnostics and repairs a native-test fixture.
- Existing graphics defaults, cache identity, official update origin and original shader pack retained. Lighting controls remain resolution-only; bloom/glare intensity and weather/time controls are not implemented.

### Automated validation

| Check | Result |
| --- | --- |
| Offline policy and launcher preflight | Passed |
| Native launcher | Passed |
| Linux portable | Passed |
| Windows runtime, launcher and packaging | Passed |
| Windows frontend tests | 583 passed, 0 failed |
| Windows native launcher suite | 683 passed, 0 failed, 11 ignored |
| Overlay tests | 53 passed, 0 failed |
| Original shader package and isolated NSIS install | All 184 replacement shaders verified in both |
| Release publication | CI draft job skipped; owner published manually on 31 December 2026 |

The diagnostic-only WARP test again reproduced access violation `c0000005`; a successful hosted job does not establish physical GPU qualification.

### Owner gameplay test — 31 December 2026

Windows 11, RTX 3050 Laptop 6 GB, NVIDIA 621.47, 16 GB DDR5; Series S at 1080p, DLSS Performance, XeSS 2× FG, Reflex Boost, draw 70%, texture detail one level down and crowd/traffic 10%. Both launcher and runtime report the exact build ID above. Latest Play lasted approximately 15 minutes and was stopped from the launcher; no Play failure reported. Initial Prepare Shaders attempt reported an installation-in-use error; a subsequent preparation succeeded.

| Measurement | Observation |
| --- | --- |
| Owner driving observations | Approximately 16–17 native FPS and 4.7–5.0 GB overlay VRAM; frame times around 58–64 ms, long frames up to 146 ms reported |
| Recent runtime log | 21.7 native FPS / 43.4 pictures shown per second in one interval |
| Latest 300-frame telemetry window (near session stop) | 24.0 native FPS, 39.7 displayed FPS; p50 44.8 ms, p95 48.4 ms, p99 49.4 ms, max 51.7 ms |
| Adapter VRAM (latest runtime counter) | 4,993 MiB used / 5,233 MiB budget; internal title-pool peak 2,191 MiB is a separate metric |
| Latest RAM headroom | 2,040 MiB minimum; process working set 5,155 MiB, process commit 16,973 MiB |
| Demand pipeline stalls | 0 in the latest window |
| GPU execution coverage | 50%, incomplete/mismatched window with 7,854 dropped spans |

Saved preferences show adaptive policy Off, baseline streaming, default pacing and Deferred translation; the captured runtime window reports Observe and baseline effective pacing. Do not infer that experimental policies were active. Scene boundaries are not captured; the latest window is close to shutdown and is not representative of all driving. Native FPS, frame-time spikes, frame generation input/present behavior, high memory pressure and distant rendering remain improvement targets. This is single-device evidence, not a matched A/B or proof of improved FPS/graphics across hardware.

### Release checksums and source

The three published assets' GitHub-reported SHA-256 digests match the successful `exjin-release-candidate` build output from [run 52921233210](https://github.com/Jin990/EXJIN/actions/runs/52921233210). Download from the official release:

| File | SHA-256 from successful Windows build |
| --- | --- |
| [EXJIN-Setup.exe](https://github.com/Jin990/EXJIN/releases/download/v0.1.14/EXJIN-Setup.exe) | `6771430e749f40300087e9dedc0f3732c6035d822978b392c5ef2da60b8af7c2` |
| [exjin-win64.zip](https://github.com/Jin990/EXJIN/releases/download/v0.1.14/exjin-win64.zip) | `173341db50578f1a127e51e1780cb1c64138ab5fc1bb380727a224202bf71852` |
| [SHA256SUMS.txt](https://github.com/Jin990/EXJIN/releases/download/v0.1.14/SHA256SUMS.txt) | `02aee7857fdd7e7bc82e07be05e286d6b5a91728a1f3029909e3dcbb1692790c` |

Verify downloaded bytes before installing. The public tag [`v0.1.14`](https://github.com/Jin990/EXJIN/tree/v0.1.14) resolves to the exact tested commit `7052b8ec69e39a4015767db6c055eb5438fb3f6b`, not the older default branch. GitHub's generated source archives therefore identify the correct revision. Keep corresponding GPL source, build scripts, necessary redistributable build inputs and third-party notices available. The exact source revision is public; third-party redistribution and complete build-input availability still require maintainer review. Hashes are not signatures or a malware scan.

## v0.1.13 Beta — Performance & Memory Update

**Historical Windows beta · superseded by v0.1.14 · physical GPU qualification pending.** [v0.1.13 release](https://github.com/Jin990/EXJIN/releases/tag/v0.1.13). The public tag points to the older documentation commit `5c5141f2519592bad20b33fa28d073a7533c7dc0`, not the tested candidate. Exact corresponding source and asset correspondence remain to be reconciled.

The integration revision `a7d65c217ed160aeb4b1eebd44da515a46cb2a9f` passed [consolidated validation](https://github.com/ss-kit/EXJIN-Test/actions/runs/52768266887) in the private development repository.

- Experimental tighten-only memory caps, measured headroom and net frame-generation reserve accounting; baseline heap policy retained in Off/Observe.
- Improved non-blocking GPU span collection and deduplicated shader-cache distrust warnings; unchanged cache keys and bundled shaders.
- Improved hardware advisor evidence labels, cache status, update modal locking and local mod import safeguards.
- Deadline streaming planner and pacing advice remain advisory; bloom/glare intensity and weather/time controls remain unavailable.

| Automated validation | Result |
| --- | --- |
| Offline policy and launcher preflight | Passed |
| Windows runtime, launcher and packaging job | Passed |
| Linux portable | Passed |
| Native launcher | Passed |
| Draft release | Skipped |

Hosted validation is not physical GPU qualification. No v0.1.13 matched gameplay results have been verified for this documentation update; earlier owner results below remain version-specific. No guaranteed FPS or VRAM improvement is claimed. The already published v0.1.13 assets still require matching-source and checksum verification.

## v0.1.12 — Runtime & Reliability Update

**Published Windows release · experimental qualification ongoing (30 December 2026).** [Download installer or portable ZIP](https://github.com/Jin990/EXJIN/releases/tag/v0.1.12).

The revised integration build `f18550a326ae7c679cc79ef493ec73c1160c42b7` passed its consolidated [validation workflow](https://github.com/ss-kit/EXJIN-Test/actions/runs/52728476401) (private development repository). Owner diagnostics identify both launcher and runtime as build `f18550a326ae-20261230102900`.

### Highlights of the tested revision

- Improved experimental memory budgeting, heap recovery and frame-generation resource accounting.
- Independent telemetry windows, improved GPU timing diagnostics and clearer memory reporting.
- Resolution-aware lens-flare correction and settings-lock reliability fix; not a general bloom intensity control.
- Startup update notification, per-version dismissal and Update & Restart implementation; end-to-end qualification remains pending.
- Compatible cache reuse and existing graphics settings retained during the owner's update. Adaptive streaming remains partly advisory.

### Owner gameplay test — 30 December 2026

A seven-minute Windows 11 playtest on an RTX 3050 Laptop 6 GB, Intel Core i5-13420H and 16 GB DDR5 RAM used Series S at 1080p, DLSS Performance, XeSS 2×, Reflex Boost, 80% draw distance and texture detail one level down.

| Observation | Result |
| --- | --- |
| Native FPS during driving | Typically 14–19, with brief dips to 12 |
| Lighter scenes | Runtime logged approximately 22 native FPS and 44 displayed pictures/s |
| Dedicated VRAM (owner overlay) | Approximately 4.9–5.1 GB |
| Graphics and perceived smoothness | Decent visuals; no noticeable stutter reported during this drive |
| Shader preparation | Completed successfully |
| Demand pipeline stalls | Zero reported in captured gameplay windows |

The session ended from the launcher without a reported Play failure. This is encouraging single-device evidence, not a controlled performance benchmark. Frame times, RAM pressure, distant vegetation and glare remain optimization priorities. GPU execution timing is incomplete and the adaptive policy was Observe; no guaranteed FPS uplift is claimed.

### Release integrity and source provenance

The public release contains `EXJIN-Setup.exe`, `exjin-win64.zip` and `SHA256SUMS.txt`. GitHub reports SHA-256 digests for all three assets; their correspondence to the revised candidate and the contents of the checksum manifest have not yet been independently verified. The public tag points to `6aafeda13ae04acd7b1643ce33ea6aeeeecda467`, not the tested revision above. Exact corresponding source and build inputs must be made available and verified before claiming source-to-binary equivalence. GitHub regular-release status does not imply stable hardware qualification.

## v0.1.11 Beta — Frame Pacing & Streaming Reliability

**Historical Windows beta · experimental, not stable (30 December 2026).** The published installer, portable ZIP and checksum file all match the successful integration build `2db9b95ec0fd-20261229201605` at revision `2db9b95ec0fde8de07d8e362401143b724092fb6`. All four validation jobs passed, the Windows launcher UI suite passed 559 tests, the isolated installer was tested, and all 184 packaged/installed original replacement shaders were verified. Hosted tests are not physical GPU qualification. The Windows WARP software-shader diagnostic still reproduces `c0000005`.

### Changes in the candidate

- Test direct command-list translation as the runtime default; select Inherit, Direct, Deferred or Auto in Control Center for controlled comparisons. The selector persists and applies to gameplay launches; no universal performance gain is established.
- Optional streaming and demand-pipeline diagnostics: storage read timing and queue pressure, pending texture upgrades, geometry uploads, and demand PSO stalls. Unmeasured values remain unknown; explicit frame generation Off is distinguished from unavailable telemetry.
- Improve experimental memory recovery, streaming priority/aging and shader scheduling policy models, including foreground/urgent traversal protection. Not all policy modules are wired into gameplay; experimental streaming caps are not applied.
- Repair Control Center visibility and update dialog stacking, restore default/automatic mip-bias reset, and warn when manual non-zero numeric mip bias bypasses the packaged road bias-undo replacement.
- Preserve shader/cache identities and the official update origin; do not wipe compatible caches. Graphics quality and performance still require matched hardware comparisons.

### Physical gameplay diagnostic — 30 December 2026

Owner-provided v0.1.11 diagnostic export, one RTX 3050 Laptop 6 GB / 16 GB RAM Windows laptop (NVIDIA 621.47). Series S, 1920 × 1080, DLSS Performance, texture detail one level down, 80% draw distance, 10% pedestrian/traffic density, Reflex Boost. Runtime telemetry enabled, policy Observe, Direct translation; the measured windows report FG backend none (1×), despite a saved XeSS generator preference.

| Measurement | Recorded observation |
| --- | --- |
| Native FPS | 15.6–29.9 across 16 overlapping windows; latest 600-frame window 22.7 |
| Latest frame time | p50 33.6 ms, p95 63.9 ms, p99 66.1 ms, max 70.8 ms |
| Long frames | Earlier windows reached 1,257.5 ms; latest window had 214 frames ≥50 ms, none ≥100 ms |
| Deferred-list waits / demand PSO stalls | Reported zero in these windows; direct mode, not proof that all stalls are fixed |
| Memory pressure | Recorded RAM headroom reached 457 MiB; latest minimum 1,917 MiB |
| Runtime VRAM counter | 460–3,025 MB window peaks; latest 2,135 MB. Counter scope is not established as total dedicated GPU usage; do not compare it directly with external VRAM readings |
| Storage reads | Latest average 0.23 ms, maximum 73.05 ms; no queued reads or pending texture upgrades in latest window |

The export does not identify scene boundaries or embed the full build ID, so these values are v0.1.11 session evidence, not a verified matched-route A/B or a guarantee that the session used the exact uploaded binary. Overlapping windows must not be summed; early stalls may include loading. No measured generated/displayed FPS is available. Investigate the long frames, low RAM headroom, distant road/foliage/texture quality and glare before claiming they are resolved. v0.1.10 results below are separate and used different settings.

### Release readiness

**Source provenance limitation:** public tag `v0.1.11` points to commit `925c96080d491448fb69c09df3c800acf29c1888`, whose runtime manifest is v0.1.9, not the actual build revision `2db9b95ec0fde8de07d8e362401143b724092fb6`. Main also retains v0.1.9 runtime source. The exact corresponding GPL source and build inputs need to be made publicly available promptly; the generated source archives for this tag do not match the distributed binaries. Hardware and rollback qualification remain pending.

**Published asset verification:** all three release asset SHA-256 digests match the Windows candidate workflow output for the exact build above. This verifies matching recorded digests, not a new malware scan or physical gameplay test.

| Published file | SHA-256 |
| --- | --- |
| `EXJIN-Setup.exe` | `467e0672e461b76f98e79fb2062b6ac08e8378925b7dc16c15110d899303b730` |
| `exjin-win64.zip` | `33f396514c33b8e51daee74de39c3e3c7a2f0d9f9c54dbeab48341493123846c` |
| `SHA256SUMS.txt` | `d342a1f3617d21845b6d860acec2c7168185eb8d2d03bfa142ad6d8afc46f8ce` |

Download from [v0.1.11 Beta](https://github.com/Jin990/EXJIN/releases/tag/v0.1.11). GitHub published this as a regular release (not a GitHub pre-release), even though EXJIN labels it Beta. The stable-channel updater may therefore offer it; Latest status does not establish stable qualification.

## v0.1.10 Beta — Runtime & Launcher Reliability

**Published Windows beta · experimental, not stable.** GitHub marks v0.1.10 as a regular release; v0.1.14 is the latest public release.

The v0.1.10 installer, ZIP and checksum file match the SHA-256 values printed by the successful candidate workflow for build `90ac5e8cf0ab-20261229171925`. The candidate passed offline policy/launcher preflight, native launcher, Linux portable and Windows validation jobs, including the original 184 packaged replacement shader checks. This is automated validation, not a physical GPU benchmark.

**Source provenance limitation:** the current public `v0.1.10` tag is still based on v0.1.9 source plus documentation and funding changes. The binary candidate was built from revision `90ac5e8cf0abfb4ff52bc8fbce5ea317fad0dc37`; the exact corresponding source still needs to be made available in this public repository. GitHub-generated source archives for the existing tag are not the matching v0.1.10 build source.

### What changed in the verified binary candidate

- **Control Center:** hardware advisor with explicit Apply, settings validation, session telemetry, diagnostic export, cache scanning and confirmed cleanup, local mod import with consent, and update-policy information.
- **Runtime diagnostics:** optional Pulse telemetry and frame-time statistics, including native versus generated/displayed cadence where measured; unavailable metrics remain unknown.
- **Experimental runtime policy:** Off is the default. Observe is diagnostic-only; Experimental can tighten adaptive VRAM reserve admission but cannot relax the existing placement cap. New pacing, memory, streaming and shader scheduling policy modules are present; not all are integrated as active runtime behavior. No automatic global performance optimization is promised.
- **Safer updates and local files:** stable-channel filtering, stricter checksum and redirect policy, cache safeguards and explicit opt-in before automatic persistent NVIDIA profile writes. PortWatch remains read-only pending a verified API; the beta-channel toggle is informational, so pre-releases still require manual download.
- **Compatibility:** original replacement shaders preserved, existing cache identities retained, graphics defaults not deliberately reduced. Keep compatible caches and do not clear them simply because the version changes.

### Physical gameplay test — 29 December 2026

**Owner-reported result: improved graphics quality, decent playable FPS and smooth perceived gameplay, with no noticeable lag in the latest feedback.** This was achieved on a budget 6 GB laptop GPU with full texture detail rather than reduced texture quality. No widespread texture flicker was reported.

| Tested hardware / settings | Configuration |
| --- | --- |
| GPU | NVIDIA GeForce RTX 3050 Laptop, 6 GB VRAM |
| CPU / RAM | Intel Core i5-13420H, 16 GB system RAM |
| Console / output | Series S, 1920 × 1080 |
| Upscaling / frame generation | DLSS Performance, XeSS 2× |
| Latency setting | NVIDIA Reflex On + Boost |
| Texture detail / sharpness | Full / Sharp |
| Draw distance | 80% |
| Pedestrian / traffic density | 40% / 40% |
| Motion blur / depth of field | Off / Off |

| Owner-reported performance sample | Observation |
| --- | --- |
| Native FPS (idle) | 18–22 FPS |
| Native FPS (driving) | 15–17 FPS |
| Frame time | 64–70 ms; occasional recorded spikes of 114–160ms |
| 1% low / 0.1% low | 11–13 FPS / 9–14 FPS |
| Observed VRAM | 4.8–5.1 GB |
| Reported RAM reading | 4.8–4.9 GB (not total system usage verified) |
| Visual quality | Great graphics, full texture detail, no widespread flicker |
| Perceived smoothness | Playable and no noticeable lag in latest owner feedback |

The earlier samples still showed intermittent frame-time spikes and an occasional distant road/water-like rendering artifact. The latest subjective report of no noticeable lag is not a claim that all frame-time spikes were eliminated. XeSS 2× improves displayed motion; the listed FPS figures are native, not measured generated output. This is a single-laptop playtest, not a controlled benchmark against v0.1.9, a guaranteed VRAM cap, or a universal hardware result. The practical priority is to preserve the improved visuals while further reducing long-frame tails.

### Qualification and known limitations

- A separate Windows WARP software-rendering diagnostic again reproduced `c0000005` in the Microsoft D3D shader compiler. This is unresolved and does not prove the same failure on physical GPUs.
- The owner has physically tested v0.1.10 on an RTX 3050 Laptop (see above). Controlled matched-route comparisons, broader GPU testing and stable qualification are still outstanding; no guaranteed FPS gain, VRAM reduction or universal compatibility is claimed.
- Windows is the primary target. Linux build validation does not establish gameplay support, and the published v0.1.10 assets are Windows-only.
- For conservative testing, retain console/default advanced settings, start with runtime experiments Off, and compare the same route and graphics settings against v0.1.9. [See the testing guide](docs/development/testing.md).

## Historical v0.1.9 — Stability & Streaming

EXJIN now focuses on stable visual quality, efficient memory use, and responsive frame pacing on both budget and higher-end PCs. The v0.1.9 candidate completed all four integration validation jobs on the private test repository at commit `27480f1879437121edcfd3a53090baa34cb3c44e`. This page documents the owner's subsequent physical RTX 3050 Laptop test. **The current public runtime, launcher and build files match the tested v0.1.9 candidate; this is not the v0.1.10 or v0.1.11 binary source. The v0.1.9 beta is now published with an installer, a portable ZIP and SHA256SUMS.txt. It was previously marked Latest, despite the Beta title; this was not stable gameplay qualification.**

### What's improved in v0.1.9

- Presets no longer overwrite experimental engine overrides, console selection, frame generation or resolution. Legacy preset override detection and explicit reset are available.
- Fixed refused/incomplete mip growth retry behavior, heap-release accounting and VRAM fit reporting.
- Restored pipeline cache identity compatibility; existing compatible shaders and pipelines can be reused without a mandatory cache wipe.
- Improved process-scoped NVIDIA compiler-thread detection and frame-time diagnostics.
- Optional memory recovery and D16_S8 depth-bias correction remain disabled by default until qualified on hardware.
- Existing premium UI, eight themes and original 184 packaged replacement shaders are retained.

### Physical gameplay test — 29 December 2026

**Playable on the owner’s 6 GB RTX 3050 Laptop with console-default advanced settings, DLSS Performance and XeSS 2× frame generation.** The owner reported good gameplay at Performance and Balanced upscaling, with lower perceived smoothness when FG was disabled. This is a limited test, not a universally validated performance claim.

| Hardware | Configuration |
| --- | --- |
| GPU / driver | NVIDIA RTX 3050 Laptop, 6001 MiB reported, driver 621.47 |
| CPU / RAM | Intel Core i5-13420H, 16 GB DDR5-4800, 12 logical processors |
| OS / output | Windows 11, 1680 × 1050 |
| Recommended tested starting point | Series S, DLSS Performance, XeSS 2×, Reflex On + Boost |
| Visual settings | Half texture detail, draw 70%, pedestrians 10%, traffic 10% in the earlier stated test configuration; advanced settings at Console/default. Density varied in later configurations. |

The owner described v0.1.9 as the best EXJIN version tested so far, with smooth perceived gameplay during high-speed driving at Performance and Balanced upscaling. Widespread flicker was not reported in the console-default runs. Frame-time spikes remain the main concern.

| Owner-reported v0.1.9 gameplay | Native (real) FPS | Observation |
| --- | --- | --- |
| DLSS Performance + XeSS 2× FG | ~17–22 during high-speed driving | Smooth perceived gameplay |
| DLSS Balanced + XeSS 2× FG | ~14–19 | Smooth perceived gameplay, higher image quality setting |
| FG disabled | Not quantified for this v0.1.9 comparison | Less smooth, mild perceived lag |
| Momentary real frame-time spikes | Not an FPS average | ~70–80 ms, occasional reported peaks near 2,000 ms (2 seconds), requiring timestamped confirmation |

These numbers are the owner's reported observations rather than video-verified or matched-route averages. Base frame times implied by 17–22 FPS are roughly 45–59 ms, and 14–19 FPS roughly 53–71 ms. Frame generation can improve displayed motion but cannot remove an underlying long render stall. The recorded diagnostic excerpt below is from the separate heavier profile; do not attribute its hitch breakdown to the console-default runs without per-session logs.

 The heavier manually customized quality profile was noticeably worse indoors: **approximately 11–13 real FPS and 5.8–6.2 GB observed VRAM**, with perceived input delay. It used full texture detail, 100% draw distance, 40% pedestrian and traffic densities, multiple non-default medium/high engine overrides, manual mip bias −1, and DLSS 2× FG in the final exported configuration. This is not evidence that the unmodified Quality preset alone causes the slowdown. Quality is intended for hardware with more headroom; the 6 GB tested recommendation remains Performance or Balanced with default advanced settings.

| Final heavy-profile diagnostic | Observed result |
| --- | --- |
| Version | Both launcher and runtime 0.1.9, build `27480f187943-20261229114608` |
| Recent hitch sample (20 entries near shutdown) | 89.4–112.1 ms real frame intervals; mean 98.4 ms |
| Deferred list wait | 34.7–60.9 ms; mean 47.2 ms |
| Inline translation / worker sleep | Mean 27.3 / 19.7 ms |
| Pipeline wait in those hitches | 0 ms |
| Shader cache | 24,289 hits, 0 misses, 0 store failures |
| Pipeline cache | 6,687 loaded with blobs; 99,819 startup entries skipped with blobs |
| RAM pressure | Graphics preload paused at 3,881 MiB headroom (4,096 MiB floor); 15,169 preloads skipped |
| DXIL memory shed | 770.7 MB across three logged batches |

The diagnostic export retains detailed runtime lines for the latest attempt only, not complete frame-by-frame statistics for all earlier runs. The FG-on/off and Performance/Balanced observations are owner-reported, and the late heavy-profile hitch sample is not a whole-session average. The additional native FPS ranges above are owner-reported; actual per-run VRAM ranges and the cause of the reported 2-second peak are not established by this export. The software-rendering WARP issue remains separately unresolved; other physical GPUs and Linux gameplay are not yet qualified.

### Recommended v0.1.9 starting settings

| Setting | 6 GB tested starting point | 8 GB suggested | 12–16+ GB suggested |
| --- | --- | --- | --- |
| Console | Series S | Series S initially | Series X |
| Output | 1680 × 1050 | 1920 × 1080 | 2560 × 1440 initially |
| Upscaling | DLSS Performance; Balanced if headroom | Supported Balanced mode | Supported Quality mode |
| Texture detail | Half / 1 level down | Full if headroom | Full |
| Draw distance | 70% | 90% | 100% |
| Pedestrian / traffic | 10% / 10% | 50% / 50% | 75–100% / 75–100% |
| Engine overrides / manual mip bias | Console/default / 0 | Console/default / 0 | Console/default / 0 |
| Frame generation | XeSS 2× optional; turn off if VRAM pressure | Supported 2× optional | Supported FG optional |
| Ray reconstruction | Off initially | Off initially | Optional on supported hardware |

Higher-end settings are suggested starting points, not tested benchmarks. Frame generation improves displayed smoothness but does not raise simulation/rendering FPS; it may add latency. Keep VRAM headroom, use default texture bias, and avoid forcing untested overrides. Keep compatible caches. No game files are distributed.

### Historical v0.1.9 maintenance plan

Some of these items were addressed by the v0.1.10 candidate; see the [current roadmap](ROADMAP.md) for remaining work.

- Frame pacing first: identify long stalls, improve deferred command-list scheduling and memory/streaming pressure only when measured evidence supports the change; use matched routes and compare native-frame-time percentiles, stall counts and visual quality. Preserve the tested console-default settings and cache compatibility.
- Fix clipped update/rollback progress overlays and shader preparation layout. Make the Play Control Center graphics-profile summary read-only; keep Customize Graphics, Memory Settings, Updates & Build, Manage Runtimes, Open Logs and Quick Access interactive.
- Verify the official-repository updater end to end (check, verified download, install, restart, explicit rollback). Offer opt-in beta updates without automatic downgrades; preserve settings, saves and compatible caches.
- Verify existing Mods menu controls and safe local mod import, enable/disable and removal. Investigate a curated PortWatch integration only after compatibility and a supported interface are verified; do not automatically execute untrusted downloads.
- Add per-attempt diagnostic attribution where needed to distinguish steady-state frame pacing from startup, suspend, shutdown and background compilation. Avoid broad engine rewrites or lowering visual quality merely to improve FPS.

## Previously published v0.1.8 Beta — Premium UI & Performance Update

An earlier publicly published beta is **v0.1.8 Beta**. See the [complete beta notes, known issues, hardware results and recommended settings](docs/releases/v0.1.8-beta.md). Download available beta assets manually from [Releases](https://github.com/Jin990/EXJIN/releases). v0.1.8 is retained as a historical release. See the current release listing; all EXJIN betas remain experimental.

**Experimental pre-release.** The automated integration workflow completed successfully, but a Windows software-rendering (WARP) diagnostic reproduced an access violation (`c0000005`) in the Microsoft D3D software shader compiler. This remains unresolved; CI did not validate physical GPU gameplay. Physical gameplay testing has been limited to one Windows laptop. It is not a stable performance or compatibility guarantee.

## Historical v0.1.8 changes

- Redesigned launcher dashboard and navigation, metallic EXJIN branding, eight glass themes, palette customization and accessibility controls.
- Six graphics tiers and Custom controls, including an optional RTX 6 GB profile; no automatic startup tuning.
- F9 and F10 overlay polish, improved percentage and pending-setting readback.
- More reliable preset/configuration persistence and an updater restricted to the official Jin990/EXJIN repository.
- Additional frame-time, CPU scheduling and VRAM-pressure diagnostics, plus opt-in hybrid CPU scheduling support. No claim of a measured universal FPS gain.
- Original replacement shader tree preserved; compatible existing EXJIN shader and pipeline caches can be reused.

## Historical v0.1.8 owner-reported gameplay testing (29 December 2026)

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

## Historical v0.1.8 known issues and workarounds

- The Windows CI software-rendering diagnostic reproduced a shader-compiler access violation (`c0000005`, `d3d10warp`). This does not establish a physical GPU crash, but the issue is unresolved; the successful overall workflow is not stable-release qualification.

- Widespread distant texture flickering was observed with Max FPS, Performance and RTX 6 GB presets. Resetting advanced Engine Overrides to **Console/default**, then using manual settings, substantially reduced it in the reported tests. The exact trigger is still under investigation.
- Vegetation shimmer was observed with XeSS 2×; it was not observed in a subsequent FG-off run. Distant trees can still look like flat imposters, and textures and objects may stream slowly while driving.
- Dull textures, excessive sunlight/headlight glare, high memory usage, low native FPS, occasional pipeline stalls and longer frame intervals are still possible. The logs showed deferred-rendering waits and RAM pressure; these are investigation leads, not proven fixes.
- Linux has automated build validation but has not received equivalent physical gameplay testing. Other GPU models, AMD and Intel GPU performance and stability are not established by the laptop test.

## Historical v0.1.8 recommended starting settings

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

1. Open [Latest public release](https://github.com/Jin990/EXJIN/releases/latest) or [all releases](https://github.com/Jin990/EXJIN/releases). v0.1.14 Beta is the latest public release (GitHub regular Latest, not a GitHub pre-release). Check the release title, asset list and qualification notes before installing. No release has full stable gameplay qualification.
2. For v0.1.14, download the [Windows installer](https://github.com/Jin990/EXJIN/releases/download/v0.1.14/EXJIN-Setup.exe) or [portable ZIP](https://github.com/Jin990/EXJIN/releases/download/v0.1.14/exjin-win64.zip), plus [SHA256SUMS.txt](https://github.com/Jin990/EXJIN/releases/download/v0.1.14/SHA256SUMS.txt). For other versions use that version's assets. Verify the downloaded file with `Get-FileHash -Algorithm SHA256 -Path <downloaded-file>` and compare the result with the same release's checksum. Older releases use their own asset names and checksums.
3. Install into the dedicated EXJIN application directory (default `%LOCALAPPDATA%\\EXJIN`), not the original VODKA installation or title directory. Select your own legally obtained compatible files.
4. Keep EXJIN data, settings, saves, bindings and caches separate from other launchers. Preserve compatible EXJIN shaders and pipelines when updating; do not delete them unnecessarily. Do not replace a running installation.

The Windows updater checks only published non-prerelease releases in the official repository; GitHub pre-releases require manual installation and do not supersede that update channel. A Beta in the release title alone does not set GitHub's pre-release flag. Linux uses the manual update path.

## Platform support and requirements

Windows 10/11 (64-bit) is primary. Linux is a secondary compatibility target; automated portable/native validation is not physical gameplay qualification. macOS is not currently supported.

- Windows 10/11 (64-bit), x86-64-v3 CPU with AVX2.
- NVIDIA RTX or AMD Radeon RX 6000+; upstream recommends at least 8 GB VRAM. AMD support is experimental.
- Direct3D 12, Shader Model 6.6, Resource Binding Tier 3; hardware ray tracing requires DXR.
- Microsoft Edge WebView2 and Direct3D 12 Agility SDK. Optional upscaling and controller runtimes are managed by the launcher.
- Your own lawfully obtained compatible title files and sufficient free storage.

## Support EXJIN

[Buy Me a Coffee — Support EXJIN Development](https://buymeacoffee.com/jin990)

Optional contributions help support development, hardware testing and performance improvements. EXJIN remains free and open-source. The original upstream contributor's funding link is retained separately.

## Feedback

Please report reproducible issues through [GitHub Issues](https://github.com/Jin990/EXJIN/issues), including the EXJIN version, GPU, driver, RAM, graphics settings and sanitized diagnostics. Do not upload title files, personal information, caches or saves. Use the [issue forms](https://github.com/Jin990/EXJIN/issues/new/choose), [contribution guide](CONTRIBUTING.md) and [security policy](SECURITY.md). The [v0.1.8 notes](docs/releases/v0.1.8-beta.md) are historical.

## Credits and disclaimer

The historical ExVodka v0.1.3 and v0.1.4 binary releases were withdrawn from the public release list and retained as archived drafts. This does not change their original attribution, source history or licensing obligations.

EXJIN is an independent community fork. Full credit goes to skuza and the original VODKA contributors for the upstream engine and launcher. Existing copyright, attribution and third-party license notices remain applicable. Third-party components are subject to their respective licenses. The [original upstream README and full credits](https://github.com/Jin990/EXJIN/blob/vodka-v0.9.2-original/README.md) identify VIctory, XCL, Darner, larp (CNF build), and numerous other community contributors. EXJIN integration contributions include FK and MK; the upstream historical changelog and original funding link are retained.

EXJIN is not affiliated with or endorsed by Rockstar Games, Take-Two, NVIDIA, AMD, Intel, Microsoft or the original VODKA project. The software is provided without warranty under its applicable licenses.

## Build from source

The default `main` branch retains older v0.1.9 runtime code. For v0.1.14 use [the exact build revision](https://github.com/Jin990/EXJIN/tree/7052b8ec69e39a4015767db6c055eb5438fb3f6b) on `exjin-v0.1.14-recovery`; do not build main expecting the current binary. Older v0.1.10–v0.1.13 public release tags still require source reconciliation. For source builds, use the pinned Rust toolchain, Visual Studio C++ build tools and Windows SDK, Node.js 24, pnpm 11.21.0, DXC and NSIS. Run `scripts/build-release.ps1` from a clean checkout, or use the manual GitHub Actions build once free runner quota is confirmed.


### Source provenance and release qualification

The v0.1.8 beta source is a verified snapshot of integration commit `ea0737b2bbe62bc071a26c2dca23f248f589679b` (FK and MK integration contributions), with public documentation updated. All source/build inputs are preserved from that tested revision; private handover documentation is excluded. The original upstream source and credits remain in repository history. The integration workflow completed successfully for that revision, including Linux portable, native launcher and offline jobs; Windows GPU tests passed but a separate WARP diagnostic reproduced an access violation. Only limited Windows hardware gameplay testing has been performed. No universal hardware or stable-release qualification is claimed.

The original replacement shader tree remains unchanged, including the 184 packaged original replacement shaders from the verified upstream reference ZIP. Build from a clean checkout using the documented scripts and verified reference input. The production workflow supports manual validation and optional release actions; do not bypass checksum, package or human review gates. Use GitHub pre-release status for opt-in beta testing; marking an experimental build as regular Latest can expose it to the stable-channel updater. Stable promotion requires separate qualification.

